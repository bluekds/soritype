//! Dictation cleanup. Replacement output is never re-scanned.
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};
use windows_sys::Win32::Globalization::{MB_ERR_INVALID_CHARS, MultiByteToWideChar};

const PUNCT: &str = ",.?!…~";
const STUTTER: &str = "그 이 저 그게 이게 저게 그거 이거 저거 그런 이런 저런 그래서 근데 그러니까 제가 저는 저희가 뭐 좀 막 이제 어떤 그냥 약간";
static FILLER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(어{2,}|음{2,}|으+음+|어+음{2,})$").unwrap());
static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+([,.?!])").unwrap());
static COMMA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",\s*([.?!])").unwrap());

pub(crate) fn decode(bytes: &[u8]) -> Option<String> {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Some(s.strip_prefix('\u{feff}').unwrap_or(s).to_owned());
    }
    let len = i32::try_from(bytes.len()).ok()?;
    let mut out = vec![0u16; bytes.len()];
    // SAFETY: CP949 has at most one UTF-16 unit per input byte.
    let n = unsafe {
        MultiByteToWideChar(
            949,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            len,
            out.as_mut_ptr(),
            len,
        )
    };
    if n == 0 {
        None
    } else {
        String::from_utf16(&out[..n as usize]).ok()
    }
}
fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn dictionary_lines(s: &str) -> impl Iterator<Item = &str> {
    s.split([
        '\n', '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
    ])
    .map(str::trim)
    .filter(|s| !s.starts_with('#'))
}
#[derive(Default)]
struct Rules {
    subs: HashMap<String, String>,
    words: HashSet<String>,
    phrases: Vec<String>,
    pattern: Option<Regex>,
    deletions: Vec<String>,
}
impl Rules {
    fn parse(s: &str) -> Option<Self> {
        let mut r = Self::default();
        for line in dictionary_lines(s) {
            let Some((a, b)) = line.split_once("=>") else {
                continue;
            };
            let (a, b) = (normalize(a), normalize(b));
            if a.is_empty() {
                continue;
            }
            if !b.is_empty() {
                r.subs.insert(a, b);
            } else if a.contains(' ') {
                r.phrases.push(a);
            } else {
                r.words.insert(a);
            }
        }
        r.phrases.sort_by_key(|s| std::cmp::Reverse(s.len()));
        r.deletions = r.words.iter().chain(&r.phrases).cloned().collect();
        r.deletions.sort_by_key(|s| std::cmp::Reverse(s.len()));
        if !r.subs.is_empty() {
            let mut keys = r.subs.keys().collect::<Vec<_>>();
            keys.sort_by_key(|s| std::cmp::Reverse(s.len()));
            r.pattern = Some(
                Regex::new(
                    &keys
                        .iter()
                        .map(|s| regex::escape(s))
                        .collect::<Vec<_>>()
                        .join("|"),
                )
                .ok()?,
            );
        }
        Some(r)
    }
    fn drop_phrases(&self, s: &str) -> String {
        let mut out = String::new();
        let mut pos = 0;
        while pos < s.len() {
            let tail = &s[pos..];
            if (pos == 0 || s.as_bytes()[pos - 1] == b' ')
                && let Some(p) = self.phrases.iter().find(|p| {
                    tail.strip_prefix(p.as_str()).is_some_and(|rest| {
                        rest.chars()
                            .next()
                            .is_none_or(|c| c == ' ' || PUNCT.contains(c))
                    })
                })
            {
                out.push(' ');
                pos += p.len();
            } else {
                let c = tail.chars().next().unwrap();
                out.push(c);
                pos += c.len_utf8();
            }
        }
        out
    }
    fn international(&self, s: &str, fillers: bool, unsegmented: bool) -> String {
        let boundary =
            |c: char| c.is_whitespace() || PUNCT.contains(c) || "、。？！，；：¡¿«»،؛؟".contains(c);
        let mut out = String::new();
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            if fillers
                && (unsegmented
                    || s[..s.len() - rest.len()]
                        .chars()
                        .next_back()
                        .is_none_or(boundary))
                && let Some(after) = self.deletions.iter().find_map(|p| {
                    rest.strip_prefix(p)
                        .filter(|tail| unsegmented || tail.chars().next().is_none_or(boundary))
                })
            {
                const COMMA: &str = ",、，،";
                const END: &str = ".?!。？！؟…";
                let comma = |c: char| COMMA.contains(c);
                let end = |c: char| END.contains(c);
                let punct = |c: char| boundary(c) && !c.is_whitespace();
                let tail = after.trim_start();
                let left = out.trim_end();
                let mut keep = left.len();
                rest = after;
                let before_comma = |c: char| punct(c) || ":;\"'‘’“”「『([{（［【〈《".contains(c);
                if tail.starts_with(comma) && (left.is_empty() || left.ends_with(before_comma)) {
                    rest = tail.trim_start_matches(comma);
                } else if tail.starts_with(end) {
                    let suffix = tail.trim_start_matches(end);
                    // A separated token can begin with punctuation, as in .NET or .5.
                    if after.len() == tail.len() || !suffix.starts_with(char::is_alphanumeric) {
                        let prev = left.trim_end_matches(comma);
                        keep = prev.len();
                        if prev.is_empty() || prev.ends_with(end) {
                            rest = suffix;
                        }
                    }
                }
                // Only fold whitespace touching the removed span.
                if keep < left.len() || rest.starts_with(punct) || rest.trim_start().is_empty() {
                    out.truncate(keep);
                }
                if out.is_empty()
                    || out.ends_with(char::is_whitespace)
                    || out.ends_with(['¡', '¿', '«'])
                {
                    rest = rest.trim_start();
                }
                continue;
            }
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
        if let Some(re) = &self.pattern {
            return re
                .replace_all(&out, |m: &regex::Captures| &self.subs[&m[0]])
                .into_owned();
        }
        out
    }
    #[cfg(test)]
    fn apply(&self, s: &str, fillers: bool) -> String {
        self.korean(s, fillers)
    }
    fn korean(&self, s: &str, fillers: bool) -> String {
        let mut s = normalize(s);
        if fillers && !self.phrases.is_empty() {
            s = self.drop_phrases(&s)
        }
        let mut out: Vec<String> = vec![];
        let mut boundary = false;
        for t in s.split_whitespace() {
            let core = t.trim_matches(|c| PUNCT.contains(c));
            if fillers && !core.is_empty() && (self.words.contains(core) || FILLER.is_match(core)) {
                boundary |= t != core;
                let suffix = t.trim_end_matches(|c| PUNCT.contains(c));
                let tail = t[suffix.len()..].trim_matches(',');
                if !tail.is_empty()
                    && let Some(prev) = out.last_mut()
                    && !prev.ends_with(['.', '?', '!', '…'])
                {
                    prev.truncate(prev.trim_end_matches(',').len());
                    prev.push_str(tail);
                }
                continue;
            }
            if fillers
                && !boundary
                && STUTTER.split_whitespace().any(|w| w == core)
                && let Some(prev) = out.last_mut()
                && prev == core
            {
                *prev = t.to_owned();
                continue;
            }
            boundary = false;
            out.push(t.to_owned());
        }
        let mut joined = out.join(" ");
        if let Some(re) = &self.pattern {
            joined = re
                .replace_all(&joined, |m: &regex::Captures| &self.subs[&m[0]])
                .into_owned();
        }
        let no_spaces = SPACE.replace_all(&joined, "$1");
        normalize(&COMMA.replace_all(no_spaces.trim_start_matches([',', ' ']), "$1"))
    }
}

#[test]
fn deletion_punctuation() {
    let r = Rules::parse("um =>\nUm =>\nyou know =>\nえーと =>\n那个 =>").unwrap();
    for (input, want) in [
        ("Well, um, I think so.", "Well, I think so."),
        ("Um .NET is good.", ".NET is good."),
        ("I use it. um .NET is good.", "I use it. .NET is good."),
        ("It costs. um .5 dollars", "It costs. .5 dollars"),
        ("um...okay", "okay"),
        ("He said: um, yes", "He said: yes"),
        ("Wait; um, yes", "Wait; yes"),
        ("\"Hello,\" um, she said", "\"Hello,\" she said"),
        ("Wait;um, yes", "Wait;um, yes"),
        ("um, hello", "hello"),
        ("um.", ""),
        ("Hello. um. Bye.", "Hello. Bye."),
        ("It is good, you know.", "It is good."),
        ("Is it, you know, good?", "Is it, good?"),
        ("um, um, hello", "hello"),
        ("Hello... um... Bye.", "Hello... Bye."),
        ("Yes, um...", "Yes..."),
        ("¿um, bien?", "¿bien?"),
        ("¡um, hola!", "¡hola!"),
        ("«um, hello»", "«hello»"),
        ("Salut ! um. Bye.", "Salut ! Bye."),
        ("Salut ! ...", "Salut ! ..."),
    ] {
        assert_eq!(r.international(input, true, false), want, "{input}");
    }
    for (opening, closing) in [("「", "」"), ("『", "』"), ("(", ")"), ("[", "]")] {
        assert_eq!(
            r.international(&format!("{opening}えーと、はい{closing}"), true, true),
            format!("{opening}はい{closing}")
        );
    }
    for p in ",、，،.?!。？！؟…".chars() {
        assert_eq!(
            r.international(&format!("a{p}um{p}b"), true, false),
            format!("a{p}b")
        );
    }
    assert_eq!(
        r.international("えーと、今日は会議です。", true, true),
        "今日は会議です。"
    );
    assert_eq!(
        r.international("我们，那个，明天开会", true, true),
        "我们，明天开会"
    );
}
#[test]
fn dictation_rules() {
    let rules = Rules::parse("acme => ACME\nactually =>\nyou know =>").unwrap();
    let other = Rules::parse("ええ =>\n那个 =>\num =>\nyou know =>").unwrap();
    assert_eq!(
        other.international("Salut ! Ça va ?", true, false),
        "Salut ! Ça va ?"
    );
    assert_eq!(
        other.international("東京ええです。", true, true),
        "東京です。"
    );
    assert_eq!(other.international("我那个说", true, true), "我说");
    assert_eq!(other.international("我那个说", false, true), "我那个说");
    assert_eq!(
        other.international("a um b you know c", true, false),
        "a b c"
    );
    assert_eq!(other.international("Salut um !", true, false), "Salut !");
    for p in "；：¡¿«»؛".chars() {
        assert_eq!(
            other.international(&format!("a{p}um{p}b"), true, false),
            format!("a{p}{p}b")
        );
    }
    let s = "어어 그 그 actually you know acme";
    assert_eq!(rules.international(s, true, false), "어어 그 그 ACME");
    assert_eq!(
        rules.international(s, false, false),
        "어어 그 그 actually you know ACME"
    );
    assert_eq!(rules.korean(s, true), "그 ACME");
}
#[derive(Default)]
pub struct Cleaner {
    path: Option<PathBuf>,
    stamp: Option<(SystemTime, u64)>,
    rules: Rules,
}
impl Cleaner {
    pub fn new(path: &Path) -> Self {
        Self {
            path: Some(path.to_owned()),
            ..Self::default()
        }
    }
    fn reload(&mut self) {
        let Some(p) = &self.path else { return };
        let meta = match p.metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.rules = Rules::default();
                self.stamp = None;
                return;
            }
            Err(_) => return,
        };
        let Ok(time) = meta.modified() else { return };
        let stamp = Some((time, meta.len()));
        if stamp == self.stamp {
            return;
        }
        if let Ok(bytes) = std::fs::read(p)
            && let Some(s) = decode(&bytes)
            && let Some(r) = Rules::parse(&s)
        {
            self.rules = r;
            self.stamp = stamp;
        }
    }
    pub fn clean(&mut self, text: &str, fillers: bool) -> String {
        self.reload();
        self.rules.korean(text, fillers)
    }
    pub fn localized(
        &mut self,
        text: &str,
        fillers: bool,
        language: crate::language::Language,
    ) -> String {
        self.reload();
        if language.korean() {
            self.rules.korean(text, fillers)
        } else {
            self.rules
                .international(text, fillers, language.separator().is_empty())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phrases() {
        let rules=Rules::parse("마이크로소프트 => Microsoft\nMicrosoft => 잘못\n이제 =>\n그 뭐냐 =>\n# 주석 => x\n마이크 => mic").unwrap();
        for (raw, want) in [
            ("어어 그래서 으음, 이걸 보시면", "그래서 이걸 보시면"),
            ("그 그 사람이 왔어요.", "그 사람이 왔어요."),
            (
                "이제 마이크로소프트에서 만든 거예요.",
                "Microsoft에서 만든 거예요.",
            ),
            ("좋습니다 음음.", "좋습니다."),
            ("지금 이제야 알았다", "지금 이제야 알았다"),
            (
                "은행에서 어음 결제를 했습니다.",
                "은행에서 어음 결제를 했습니다.",
            ),
            ("어, 알겠어", "어, 알겠어"),
            ("엄 팀장님 흠 잡을 데가 없다", "엄 팀장님 흠 잡을 데가 없다"),
            ("정말! 정말 중요한 일입니다.", "정말! 정말 중요한 일입니다."),
            ("그래. 그래?", "그래. 그래?"),
            ("진짜 진짜 좋아요 하나 하나", "진짜 진짜 좋아요 하나 하나"),
            ("안녕? 음음.", "안녕?"),
            ("그 뭐냐 그거 주세요", "그거 주세요"),
            ("그 뭐냐고 물었다", "그 뭐냐고 물었다"),
            ("그게 어어, 그게 맞아요", "그게 그게 맞아요"),
            ("그  뭐냐\t그거", "그거"),
            ("어음음 안녕, .", "안녕."),
        ] {
            assert_eq!(rules.apply(raw, true), want)
        }
        assert_eq!(
            rules.apply("어어 그 그 이제 마이크", false),
            "어어 그 그 이제 mic"
        );
    }
    #[test]
    fn reload_and_delete() {
        let p = std::env::temp_dir().join(format!("soritype-clean-{}.txt", std::process::id()));
        let mut cleaner = Cleaner::new(&p);
        std::fs::File::create_new(&p).unwrap();
        std::fs::write(&p, "가 => 좋아").unwrap();
        assert_eq!(cleaner.clean("가", true), "좋아");
        std::fs::write(&p, [0x81]).unwrap();
        assert_eq!(cleaner.clean("가", true), "좋아");
        std::fs::write(&p, [0xb0, 0xa1, b'=', b'>', b'x']).unwrap();
        assert_eq!(cleaner.clean("가", true), "x");
        std::fs::remove_file(p).unwrap();
        assert_eq!(cleaner.clean("가", true), "가");
    }
    #[test]
    fn encoding() {
        assert_eq!(decode("\u{feff}\u{feff}x".as_bytes()).unwrap(), "\u{feff}x");
        let rules = Rules::parse("A => X\rB => Y\r\nC => Z").unwrap();
        assert_eq!(rules.apply("A B C", false), "X Y Z");
        assert_eq!(decode(&[0xb0, 0xa1]).unwrap(), "가");
        assert_eq!(decode(b"\xef\xbb\xbfabc").unwrap(), "abc");
        assert!(decode(&[0x81]).is_none());
    }
}
