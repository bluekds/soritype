use crate::{language::Language, update::http::Cancel};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
mod process;
use process::Server;

pub const MODEL: &str = "Hy-MT3-1.8B-Q4_K_M.gguf";
pub const ENGINE: &str = "b13368";
pub const DIR: &str = "hy-mt3-1.8b";
fn hangul(c: char) -> bool {
    matches!(c,'가'..='힣'|'\u{3131}'..='\u{318e}'|'\u{1100}'..='\u{11ff}')
}
fn kana(c: char) -> bool {
    matches!(c,'\u{3041}'..='\u{309f}'|'\u{30a1}'..='\u{30fa}'|'\u{30fc}'..='\u{30ff}'|'\u{ff66}'..='\u{ff9f}')
}
fn glossary(text: &str, rules: &str, target: Language) -> String {
    let text = text.to_ascii_lowercase();
    let mut hits = Vec::new();
    for line in crate::clean::dictionary_lines(rules) {
        let Some((a, b)) = line.split_once("=>") else {
            continue;
        };
        let (a, b) = (a.trim(), b.trim());
        if a.is_empty() || b.is_empty() {
            continue;
        }
        for (src, dst) in [(a, b), (b, a)] {
            if (!target.korean() && dst.contains(hangul))
                || (target.code() != "ja" && dst.contains(kana))
            {
                continue;
            }
            let key = src.to_ascii_lowercase();
            // Letters that are written without spaces do not extend a word: "PR을".
            let word = |c: char| {
                c == '_'
                    || c.is_alphanumeric()
                        && !matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3040}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}')
            };
            if text.match_indices(&key).any(|(i, _)| {
                !(key.starts_with(word) && text[..i].ends_with(word)
                    || key.ends_with(word) && text[i + key.len()..].starts_with(word))
            }) {
                hits.push((src, dst))
            }
        }
    }
    hits.sort_by_key(|(s, _)| std::cmp::Reverse(s.chars().count()));
    hits.into_iter()
        .take(20)
        .map(|(a, b)| format!("{a} translates to {b}"))
        .collect::<Vec<_>>()
        .join("\n")
}
fn prompt(text: &str, target: Language, rules: &str) -> String {
    let lang = target.localized_name(false);
    let mut prefix = glossary(text, rules, target);
    if !prefix.is_empty() {
        prefix = format!("Reference the following translations:\n{prefix}\n\n")
    }
    format!(
        "{prefix}Translate the following text into {lang}. Note that you should only output the translated result without any additional explanation:\n\n{text}"
    )
}
fn clean(text: &str, check_hangul: bool) -> Result<String> {
    let out = text
        .split(|c: char| c.is_control() || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    ensure!(!out.is_empty(), crate::text::mt_test());
    if check_hangul {
        ensure!(
            out.chars().filter(|&c| hangul(c)).count() * 5 <= out.chars().count(),
            crate::text::mt_test()
        )
    }
    Ok(out)
}
/// Whether there is an NVIDIA device at all, and the first one with enough free memory.
fn device(s: &str) -> (bool, Option<&str>) {
    let cards: Vec<_> = s
        .lines()
        .filter_map(|line| {
            let (id, name) = line.trim().split_once(':')?;
            let n = id.strip_prefix("Vulkan")?;
            let free = name
                .trim()
                .strip_suffix(" MiB free)")?
                .split_whitespace()
                .next_back()?
                .parse::<u32>()
                .ok()?;
            (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && name.contains("NVIDIA"))
                .then_some((id, free))
        })
        .collect();
    let roomy = cards.iter().find(|c| c.1 >= 2400);
    (!cards.is_empty(), roomy.map(|c| c.0))
}
fn remaining(end: Instant) -> Result<Duration> {
    end.checked_duration_since(Instant::now())
        .filter(|v| !v.is_zero())
        .context(crate::text::mt_timeout())
}
fn response(raw: &[u8]) -> Result<&[u8]> {
    let i = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .context("headers")?;
    let mut lines = std::str::from_utf8(&raw[..i])?.lines();
    let status = lines.next().unwrap_or_default();
    ensure!(status.starts_with("HTTP/1."));
    ensure!(status.split_whitespace().nth(1) == Some("200"), "{status}");
    let body = &raw[i + 4..];
    for line in lines {
        let (name, v) = line.split_once(':').context("header")?;
        if name.eq_ignore_ascii_case("Content-Length") {
            ensure!(body.len() == v.trim().parse::<usize>()?)
        }
    }
    Ok(body)
}
fn request(
    port: u16,
    key: &str,
    data: Option<&str>,
    end: Instant,
    cancel: &Cancel,
) -> Result<Vec<u8>> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut socket = TcpStream::connect_timeout(&addr, remaining(end)?)?;
    let path = if data.is_some() {
        "POST /v1/chat/completions"
    } else {
        "GET /health"
    };
    let body = data.unwrap_or_default();
    socket.set_write_timeout(Some(remaining(end)?))?;
    socket.write_all(format!("{path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes())?;
    let mut raw = Vec::new();
    let mut buf = [0; 8192];
    loop {
        cancel.check()?;
        socket.set_read_timeout(Some(remaining(end)?.min(Duration::from_millis(500))))?;
        let n = match socket.read(&mut buf) {
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            other => other?,
        };
        if n == 0 {
            break;
        }
        ensure!(raw.len() + n <= 1 << 20);
        raw.extend_from_slice(&buf[..n]);
    }
    Ok(response(&raw)?.to_vec())
}
struct Instance {
    child: Server,
    port: u16,
    key: String,
    ready: bool,
}
impl Instance {
    fn start(root: &Path, gpu: Option<&str>, threads: usize) -> Result<Self> {
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let key = process::secret()?;
        let model = root.join(DIR).join(MODEL);
        let mode = if let Some(id) = gpu {
            format!("--device {id} -ngl 99")
        } else {
            format!("--device none --no-repack -t {threads}")
        };
        let args = format!(
            "-m \"{}\" -c 4096 -np 1 --no-webui --no-slots --offline --cache-ram 0 --load-mode none --threads-http 2 --host 127.0.0.1 --port {port} {mode}",
            model.display()
        );
        let child = Server::start(root, &args, &key)?;
        Ok(Self {
            child,
            port,
            key,
            ready: false,
        })
    }
    fn run(&mut self, data: &str, end: Instant, cancel: &Cancel) -> Result<Value> {
        let until = end.min(Instant::now() + Duration::from_secs(60));
        while !self.ready {
            cancel.check()?;
            ensure!(self.child.alive(), crate::text::mt_exit());
            remaining(until)?;
            self.ready = request(
                self.port,
                &self.key,
                None,
                until.min(Instant::now() + Duration::from_millis(500)),
                cancel,
            )
            .is_ok();
            if !self.ready {
                thread::sleep(Duration::from_millis(50))
            }
        }
        Ok(serde_json::from_slice(&request(
            self.port,
            &self.key,
            Some(data),
            end,
            cancel,
        )?)?)
    }
}
fn answer(reply: &Value, check_hangul: bool) -> Result<String> {
    let choice = &reply["choices"][0];
    ensure!(choice["finish_reason"] == "stop", crate::text::mt_test());
    clean(
        choice["message"]["content"].as_str().context("content")?,
        check_hangul,
    )
}
/// Where the last translation ran.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Gpu,
    Cpu,
    LowMemory,
}
struct Started {
    card: bool,
    on_gpu: bool,
    server: Result<Instance>,
}
pub struct Translator {
    root: PathBuf,
    threads: usize,
    /// The GPU may be tried. A GPU failure clears this, low memory does not.
    gpu: bool,
    on_gpu: bool,
    server: Option<Instance>,
    pending: Option<thread::JoinHandle<Started>>,
    pub(crate) last: Instant,
    pub(crate) cancel: Cancel,
}
impl Translator {
    pub fn new(root: PathBuf, gpu: bool, threads: usize) -> Self {
        let threads = if threads == 0 {
            (thread::available_parallelism().map_or(2, usize::from) / 2).clamp(1, 8)
        } else {
            threads
        };
        Self {
            root,
            gpu,
            on_gpu: false,
            threads,
            server: None,
            pending: None,
            last: Instant::now(),
            cancel: Cancel::default(),
        }
    }
    pub(crate) fn gpu_allowed(&self) -> bool {
        self.gpu
    }
    /// Stops the process and tells whether the next one may try the GPU.
    pub(crate) fn close(mut self) -> bool {
        let _ = self.join();
        self.gpu
    }
    pub fn place(&self) -> Place {
        match (self.on_gpu, self.gpu) {
            (true, _) => Place::Gpu,
            (_, true) => Place::LowMemory,
            _ => Place::Cpu,
        }
    }
    pub fn preload(&mut self) {
        let rested = self.last.elapsed() >= Duration::from_secs(120);
        self.last = Instant::now();
        // Take over a process that was started for a recording without speech.
        if self.pending.as_ref().is_some_and(|p| p.is_finished()) {
            let _ = self.join();
        }
        if self.pending.is_some() {
            return;
        }
        // After a short rest, see whether the GPU has room again.
        let look = rested && self.place() == Place::LowMemory;
        if !look && self.server.as_ref().is_some_and(|s| s.child.alive()) {
            return;
        }
        self.server = None;
        let (root, gpu, threads) = (self.root.clone(), self.gpu, self.threads);
        let cancel = self.cancel.clone();
        self.pending = Some(thread::spawn(move || {
            let list = gpu.then(|| process::devices(&root, &cancel).unwrap_or_default());
            let (card, id) = device(list.as_deref().unwrap_or_default());
            let start = || {
                cancel.check()?;
                Instance::start(&root, id, threads)
            };
            Started {
                card,
                on_gpu: id.is_some(),
                server: start(),
            }
        }));
    }
    fn join(&mut self) -> Result<()> {
        if let Some(handle) = self.pending.take() {
            let new = handle
                .join()
                .map_err(|_| anyhow::anyhow!(crate::text::mt_exit()))?;
            self.gpu &= new.card && !(new.on_gpu && new.server.is_err());
            self.on_gpu = new.on_gpu;
            self.server = Some(new.server?);
        }
        Ok(())
    }
    pub fn translate(&mut self, text: &str, target: Language) -> Result<String> {
        let end = Instant::now() + Duration::from_secs(90);
        let rules = fs::read(self.root.with_file_name("translations.txt"))
            .ok()
            .and_then(|b| crate::clean::decode(&b))
            .unwrap_or_default();
        let data = json!({
            "messages": [{"role": "user", "content": prompt(text, target, &rules)}],
            "temperature": 0,
            "max_tokens": (text.chars().count() * 4 + 128).min(3000)
        })
        .to_string();
        for retry in [false, true] {
            self.cancel.check()?;
            remaining(end)?;
            self.preload();
            let result = self
                .join()
                .and_then(|_| self.server.as_mut().unwrap().run(&data, end, &self.cancel));
            self.last = Instant::now();
            // Another process or device would give the same bad answer.
            let error = match result {
                Ok(reply) => return answer(&reply, !target.korean()),
                Err(e) => e,
            };
            // The socket can close just before the process handle is signalled.
            let dead = self
                .server
                .as_ref()
                .is_some_and(|s| !s.child.running_after(50));
            self.server = None;
            if self.on_gpu {
                self.gpu = false
            }
            if retry || (!self.on_gpu && !dead) {
                return Err(error);
            }
        }
        unreachable!()
    }
}
impl Drop for Translator {
    fn drop(&mut self) {
        let _ = self.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terms_and_output() {
        let ko = Language::default();
        let en = Language::parse("en").unwrap();
        assert_eq!(
            clean(" \r\nHello\t\u{0b}there\u{2028}!\0", true).unwrap(),
            "Hello there !"
        );
        assert!(clean("\n\t", false).is_err());
        assert!(clean("a가", true).is_err());
        assert!(clean("abcd가", true).is_ok());
        assert_eq!(
            device(
                " Vulkan0: NVIDIA card (8192 MiB, 2399 MiB free)\n Vulkan1: AMD (4096 MiB, 3000 MiB free)\n Vulkan2: NVIDIA card (4096 MiB, 2400 MiB free)"
            ),
            (true, Some("Vulkan2"))
        );
        for (list, card) in [
            (" Vulkan0: NVIDIA card (8192 MiB, 2399 MiB free)", true),
            (" Vulkan0: AMD (16384 MiB, 16000 MiB free)", false),
            ("", false),
        ] {
            assert_eq!(device(list), (card, None));
        }
        let rules = "# bad => line\nPR => 홍보\n풀 리퀘스트 => pull request\nempty =>\n => none";
        assert_eq!(
            glossary("PULL REQUEST, pr! empty none bad", rules, ko),
            "pull request translates to 풀 리퀘스트\nPR translates to 홍보"
        );
        assert!(glossary("spring pr2 _PR Präsident épr", rules, ko).is_empty());
        assert!(prompt("풀 리퀘스트",en,rules).starts_with("Reference the following translations:\n풀 리퀘스트 translates to pull request\n\nTranslate the following text into English."));
        assert_eq!(
            glossary("abc", &"abc => def\n".repeat(30), en)
                .lines()
                .count(),
            20
        );
    }
    #[test]
    fn low_memory_is_not_final() {
        let start = |card, on_gpu| {
            // The folder does not exist, so a second start fails too.
            let mut mt = Translator::new(std::env::temp_dir().join("no-translator"), true, 1);
            mt.pending = Some(thread::spawn(move || Started {
                card,
                on_gpu,
                server: Err(anyhow::anyhow!("start")),
            }));
            mt
        };
        for (card, on_gpu, allowed) in [
            (true, false, true),
            (false, false, false),
            (true, true, false),
        ] {
            // Stopped before any translation.
            assert_eq!(start(card, on_gpu).close(), allowed);
        }
        let mut mt = start(true, false);
        assert!(mt.join().is_err());
        assert_eq!(mt.place(), Place::LowMemory);
        let mut mt = start(true, true);
        assert!(mt.translate("x", Language::default()).is_err());
        assert_eq!((mt.gpu_allowed(), mt.place()), (false, Place::Cpu));
    }
    #[test]
    fn languages() {
        for (code, name) in [
            ("ko", "Korean"),
            ("en", "English"),
            ("ja", "Japanese"),
            ("zh", "Chinese"),
            ("es", "Spanish"),
            ("fr", "French"),
            ("de", "German"),
            ("it", "Italian"),
            ("pt", "Portuguese"),
            ("nl", "Dutch"),
            ("pl", "Polish"),
            ("el", "Greek"),
            ("vi", "Vietnamese"),
            ("ar", "Arabic"),
        ] {
            let target = Language::parse(code).unwrap();
            assert_eq!(
                prompt("x", target, ""),
                format!(
                    "Translate the following text into {name}. Note that you should only output the translated result without any additional explanation:\n\nx"
                )
            );
            for (word, language) in [
                ("사과", "ko"),
                ("リンゴ", "ja"),
                ("りんご", "ja"),
                ("ﾘﾝｺﾞ", "ja"),
            ] {
                for rules in [format!("apple => {word}"), format!("{word} => apple")] {
                    assert_eq!(
                        !glossary("Apple", &rules, target).is_empty(),
                        code == language
                    );
                }
            }
            let reply = json!({"choices":[{"finish_reason":"stop","message":{"content":"한글"}}]});
            assert_eq!(answer(&reply, !target.korean()).is_ok(), target.korean());
        }
    }
    #[test]
    fn local_http() -> Result<()> {
        for (code, n, slow, ok) in [
            (200, 2, false, true),
            (401, 2, false, false),
            (500, 2, false, false),
            (200, 1, false, false),
            (200, 1 << 20, false, false),
            (200, 2, true, false),
        ] {
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            let port = listener.local_addr()?.port();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = vec![];
                while !buf.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    stream.read_exact(&mut b).unwrap();
                    buf.push(b[0])
                }
                let headers = String::from_utf8(buf).unwrap();
                assert!(
                    headers.contains("Authorization: Bearer test\r\n")
                        && headers.contains("Connection: close\r\n")
                );
                if slow {
                    thread::sleep(Duration::from_millis(400))
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 {code} status\r\nContent-Length: {}\r\n\r\n{}",
                    n.max(2),
                    "x".repeat(n)
                );
            });
            let r = request(
                port,
                "test",
                None,
                Instant::now() + Duration::from_millis(if slow { 200 } else { 3000 }),
                &Cancel::default(),
            );
            assert_eq!(r.is_ok(), ok);
            server.join().unwrap();
            assert!(
                request(
                    port,
                    "test",
                    None,
                    Instant::now() + Duration::from_millis(30),
                    &Cancel::default()
                )
                .is_err()
            )
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires an isolated translator folder"]
    fn real() -> Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject,
        };
        let root =
            PathBuf::from(std::env::var_os("SORITYPE_TRANSLATOR").context("SORITYPE_TRANSLATOR")?);
        if let Some(zip) = std::env::var_os("SORITYPE_TRANSLATOR_ZIP") {
            use crate::update::{archive::Stage, translator};
            let tmp = Stage::new(&std::env::temp_dir())?;
            let install = tmp.0.join("translator");
            let cache = install.join("cache");
            fs::create_dir_all(&cache)?;
            let spec = translator::package();
            fs::hard_link(zip, spec.server.file.cached(&cache))?;
            for f in spec.files {
                fs::hard_link(root.join(DIR).join(&f.id), f.cached(&cache))?
            }
            let runtime = tmp.0.join("runtime");
            fs::create_dir(&runtime)?;
            for dll in ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"] {
                fs::hard_link(root.join(ENGINE).join(dll), runtime.join(dll))?
            }
            // Any cache miss cancels the test before HTTP.
            translator::install(&install, &Cancel::with_file(cache.clone()), false, |_| {})?;
            ensure!(translator::ready(&install));
            ensure!(install.join(ENGINE).read_dir()?.count() == 27);
            ensure!(!spec.server.file.cached(&cache).exists());
            fs::remove_file(install.join(DIR).join("LICENSE.txt"))?;
            ensure!(!translator::ready(&install));
        }
        let ko = Language::parse("ko").unwrap();
        let en = Language::parse("en").unwrap();
        for gpu in [false, true] {
            let mut mt = Translator::new(root.clone(), gpu, 0);
            mt.preload();
            let hello = mt.translate("안녕하세요.", en)?;
            eprintln!("GPU {gpu}: {hello}");
            ensure!(hello.bytes().any(|c| c.is_ascii_alphabetic()));
            ensure!(mt.place() == if gpu { Place::Gpu } else { Place::Cpu });
            ensure!(
                mt.translate("Good morning.", ko)?
                    .chars()
                    .any(|c| ('가'..='힣').contains(&c))
            );
            let ja = mt.translate("오늘 날씨가 정말 좋네요.", Language::parse("ja").unwrap())?;
            let ar = mt.translate("좋은 아침입니다.", Language::parse("ar").unwrap())?;
            let de = mt.translate("Heute ist das Wetter sehr schön.", ko)?;
            eprintln!("{ja} / {ar} / {de}");
            ensure!(
                ja.contains(kana)
                    && ar.contains(|c: char| ('\u{0620}'..='\u{064a}').contains(&c))
                    && de.contains(hangul)
            );
            let file = root.with_file_name("translations.txt");
            let mut f = fs::File::create_new(&file)?;
            f.write_all("소리별 => Soristar".as_bytes())?;
            drop(f);
            let result = mt.translate("소리별을 사용합니다.", en);
            fs::remove_file(file)?;
            ensure!(result?.to_ascii_lowercase().contains("soristar"));
            mt.server.as_ref().unwrap().child.kill();
            ensure!(!mt.translate("감사합니다.", en)?.is_empty());
            let h = mt.server.as_ref().unwrap().child.handle();
            drop(mt);
            ensure!(unsafe { WaitForSingleObject(h.as_raw_handle(), 0) } == WAIT_OBJECT_0);
        }
        // Started on the CPU for lack of GPU memory: move to the GPU only after a rest.
        // The second case has not translated anything before the rest.
        for rests in [&[0, 60, 121][..], &[121]] {
            let mut mt = Translator::new(root.clone(), true, 0);
            let server = Instance::start(&root, None, mt.threads);
            let pending = thread::spawn(move || Started {
                card: true,
                on_gpu: false,
                server,
            });
            while !pending.is_finished() {
                thread::sleep(Duration::from_millis(10))
            }
            mt.pending = Some(pending);
            for &rest in rests {
                mt.last = Instant::now() - Duration::from_secs(rest);
                let begin = Instant::now();
                mt.translate("안녕하세요.", en)?;
                eprintln!("{rest} s rest: {:?} {:?}", mt.place(), begin.elapsed());
                ensure!(
                    mt.place()
                        == if rest > 120 {
                            Place::Gpu
                        } else {
                            Place::LowMemory
                        }
                );
            }
        }
        Ok(())
    }
}
