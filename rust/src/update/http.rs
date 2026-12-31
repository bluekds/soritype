use super::archive::{directory, regular};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Response, Url, header::*};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};
use tokio::time::{sleep, timeout};
pub const MIB: u64 = 1 << 20;
#[derive(Clone, Debug, serde::Deserialize)]
pub struct FileSpec {
    pub id: String,
    pub url: String,
    pub size: u64,
    pub sha: String,
}
pub type Progress<'a> = dyn FnMut(&str, u64, u64, u8) + 'a;
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>, Option<Arc<PathBuf>>);
impl Cancel {
    pub fn with_file(path: PathBuf) -> Self {
        Self(Arc::default(), Some(Arc::new(path)))
    }
    fn before_request(&self) -> Result<()> {
        // The polling thread may still be asleep at a mirror boundary.
        if self.1.as_ref().is_some_and(|p| p.exists()) {
            self.stop();
        }
        self.check()
    }
    pub fn stop(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn check(&self) -> Result<()> {
        ensure!(!self.0.load(Ordering::Acquire), crate::text::canceled());
        Ok(())
    }
}
pub fn hash(path: &Path) -> Result<String> {
    regular(path)?;
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
pub fn matches(path: &Path, size: u64, sha: &str) -> bool {
    path.metadata().is_ok_and(|m| m.len() == size) && hash(path).is_ok_and(|s| s == sha)
}
pub fn run<T>(task: impl Future<Output = Result<T>>) -> Result<T> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let r = rt.block_on(task);
    rt.shutdown_background();
    r
}
#[derive(Clone)]
pub struct Http {
    client: Client,
    pub cancel: Cancel,
}
pub fn builder(seconds: u64) -> reqwest::ClientBuilder {
    let t = Duration::from_secs(seconds);
    super::proxy::configure(Client::builder())
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .user_agent(concat!("soritype/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(t)
        .read_timeout(t)
}
impl Http {
    pub fn new(seconds: u64, cancel: Cancel) -> Result<Self> {
        Ok(Self {
            client: builder(seconds).build()?,
            cancel,
        })
    }
    #[doc(hidden)]
    pub fn fixture(client: Client) -> Self {
        Self {
            client,
            cancel: Cancel::default(),
        }
    }
    async fn bounded<T>(
        &self,
        duration: Duration,
        task: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let watch = async {
            loop {
                self.cancel.check()?;
                sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::select! {biased;result=watch=>result,r=timeout(duration,task)=>r.context(crate::text::response_timed_out())?}
    }
    async fn open(
        &self,
        url: &str,
        token: Option<&str>,
        resume: Option<(u64, &str)>,
        head: bool,
    ) -> Result<Response> {
        let mut next = Url::parse(url).context(crate::text::invalid_url())?;
        let mut token = token;
        for hop in 0..=10 {
            ensure!(
                next.scheme() == "https" && next.username().is_empty() && next.password().is_none(),
                crate::text::https_required()
            );
            self.cancel.before_request()?;
            let mut q = self
                .client
                .request(
                    if head {
                        reqwest::Method::HEAD
                    } else {
                        reqwest::Method::GET
                    },
                    next.clone(),
                )
                .header(ACCEPT_ENCODING, "identity");
            if next.host_str() == Some("api.github.com") {
                q = q.header(ACCEPT, "application/vnd.github+json");
            }
            if hop > 0 && next.origin().ascii_serialization() != "https://huggingface.co" {
                token = None;
            }
            q = authorize(q, &next, token)?;
            if let Some((n, v)) = resume {
                q = q.header(RANGE, format!("bytes={n}-")).header(IF_RANGE, v);
            }
            let r = q.send().await.map_err(|e| e.without_url())?;
            if !matches!(r.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                return Ok(r);
            }
            next = next.join(
                r.headers()
                    .get(LOCATION)
                    .context(crate::text::missing_redirect_url())?
                    .to_str()?,
            )?;
        }
        bail!(crate::text::too_many_redirects())
    }
    pub async fn model_bytes(&self, url: &str, token: Option<&str>) -> Result<Option<u64>> {
        self.bounded(Duration::from_secs(60), async {
            let r = self.open(url, token, None, true).await?;
            if r.status() == 404 {
                return Ok(None);
            }
            ensure!(
                r.status() == 200,
                crate::text::UpdateDetail::Http(r.status().as_u16())
            );
            let n = r
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .unwrap_or(1u64 << 30);
            ensure!(n > 0 && n <= 1 << 30, crate::text::model_too_large());
            Ok(Some(n))
        })
        .await
    }
    pub async fn small(
        &self,
        url: &str,
        token: Option<&str>,
        total: Duration,
    ) -> Result<Option<Vec<u8>>> {
        self.bounded(total, async {
            let mut r = self.open(url, token, None, false).await?;
            if r.status() == 404 {
                return Ok(None);
            }
            ensure!(r.status() == 200, "HTTP {}", r.status());
            ensure!(
                r.content_length().is_none_or(|n| n <= 8 * MIB),
                crate::text::response_too_large()
            );
            let mut out = Vec::new();
            while let Some(b) = r.chunk().await.map_err(|e| e.without_url())? {
                ensure!(
                    out.len() + b.len() <= 8 << 20,
                    crate::text::response_too_large()
                );
                out.extend(b);
            }
            Ok(Some(out))
        })
        .await
    }
    pub async fn fetch_public(
        &self,
        spec: &FileSpec,
        primary: Option<String>,
        dir: &Path,
        progress: &mut Progress<'_>,
    ) -> Result<PathBuf> {
        spec.validate(dir)?;
        ensure!(!spec.sha.is_empty(), "missing public digest");
        let mut peak = 0;
        let mut last_attempt = 0;
        let mut report = |id: &str, n: u64, total: u64, attempt: u8| {
            // OnOutput divides by 1024. Reserve its last step for a verified file.
            last_attempt = attempt;
            let limit = if total >= 1024 {
                total / 1024 * 1024 - 1
            } else {
                total.saturating_sub(1)
            };
            peak = peak.max(n.min(limit));
            progress(id, peak, total, attempt);
        };
        let path = timeout(Duration::from_secs(3600), async {
            if let Some(url) = primary {
                let first = FileSpec {
                    url,
                    ..spec.clone()
                };
                if let Ok(path) = self.fetch(&first, dir, None, false, &mut report).await {
                    return Ok(path);
                }
                self.cancel.before_request()?;
                // If-Range validators are scoped to the original resource.
                let key = spec.cache_key();
                for suffix in ["validator", "part"] {
                    if let Err(e) = fs::remove_file(dir.join(format!("{key}.{suffix}")))
                        && e.kind() != std::io::ErrorKind::NotFound
                    {
                        return Err(e.into());
                    }
                }
            }
            self.fetch(spec, dir, None, false, &mut report).await
        })
        .await
        .context(crate::text::file_timed_out())??;
        progress(&spec.id, spec.size, spec.size, last_attempt);
        Ok(path)
    }
    pub async fn fetch(
        &self,
        s: &FileSpec,
        dir: &Path,
        token: Option<&str>,
        installer: bool,
        progress: &mut Progress<'_>,
    ) -> Result<PathBuf> {
        s.validate(dir)?;
        let key = if installer {
            s.id.clone()
        } else {
            s.cache_key()
        };
        let part = dir.join(format!("{key}.part"));
        let tag = dir.join(format!("{key}.validator"));
        let dst = dir.join(&key);
        self.cancel.check()?;
        if !installer && !s.sha.is_empty() && matches(&dst, s.size, &s.sha) {
            progress(&s.id, s.size, s.size, 0);
            return Ok(dst);
        }
        let reset = || {
            let _ = fs::remove_file(&part);
            let _ = fs::remove_file(&tag);
        };
        if installer || s.sha.is_empty() {
            reset();
        }
        let result = self
            .bounded(
                Duration::from_secs(if installer { 900 } else { 3600 }),
                async {
                    for attempt in 0..=if installer { 0 } else { 3 } {
                        self.cancel.check()?;
                        let mut delay = 1 << attempt;
                        let mut retry = false;
                        let step = async {
                            let mut offset = 0;
                            let mut old = String::new();
                            if !installer
                                && !s.sha.is_empty()
                                && regular(&part).is_ok()
                                && regular(&tag).is_ok()
                                && tag.metadata()?.len() <= 2048
                            {
                                let n = part.metadata()?.len();
                                old = fs::read_to_string(&tag).unwrap_or_default();
                                if n > 0 && n <= s.size && valid(&old) {
                                    offset = n;
                                }
                            }
                            progress(&s.id, offset, s.size, attempt);
                            let mut r = self
                                .open(
                                    &s.url,
                                    token,
                                    (offset > 0).then_some((offset, old.as_str())),
                                    false,
                                )
                                .await
                                .inspect_err(|e| {
                                    retry = e.is::<reqwest::Error>();
                                })?;
                            let status = r.status().as_u16();
                            if status == 429 || (500..600).contains(&status) {
                                retry = true;
                                if let Some(s) =
                                    r.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok())
                                {
                                    let after = s.parse().ok().or_else(|| {
                                        httpdate::parse_http_date(s).ok().map(|t| {
                                            t.duration_since(SystemTime::now())
                                                .unwrap_or_default()
                                                .as_secs()
                                        })
                                    });
                                    delay = after.unwrap_or(delay).clamp(delay, 60);
                                }
                                bail!("HTTP {status}");
                            }
                            if status == 416 && offset > 0 {
                                if !matches(&part, s.size, &s.sha) {
                                    reset();
                                    retry = true;
                                    bail!(crate::text::invalid_resume_position());
                                }
                                return Ok(());
                            }
                            let validator = [ETAG, LAST_MODIFIED]
                                .into_iter()
                                .filter_map(|h| r.headers().get(h)?.to_str().ok())
                                .find(|v| valid(v))
                                .unwrap_or("")
                                .to_owned();
                            let mut file = match status {
                                206 if offset > 0 => {
                                    let expected =
                                        format!("bytes {}-{}/{}", offset, s.size - 1, s.size);
                                    if r.headers().get(CONTENT_RANGE).and_then(|x| x.to_str().ok())
                                        != Some(&expected)
                                        || (!validator.is_empty() && validator != old)
                                    {
                                        reset();
                                        retry = true;
                                        bail!(crate::text::invalid_resume_response());
                                    }
                                    // Never append to a pre-existing hard link.
                                    let f = OpenOptions::new().append(true).open(&part)?;
                                    super::archive::single_link(&f)?;
                                    f
                                }
                                200 => {
                                    reset();
                                    if offset != 0 {
                                        progress(&s.id, 0, s.size, attempt);
                                    }
                                    offset = 0;
                                    if !s.sha.is_empty()
                                        && !validator.is_empty()
                                        && validator.len() <= 2048
                                    {
                                        File::create_new(&tag)?.write_all(validator.as_bytes())?;
                                    }
                                    File::create_new(&part)?
                                }
                                _ => bail!("HTTP {status}"),
                            };
                            let total = response_total(
                                offset,
                                r.content_length(),
                                s.size,
                                s.sha.is_empty(),
                            );
                            if let Some(n) = r.content_length() {
                                ensure!(
                                    n <= s.size - offset
                                        && (s.sha.is_empty() || n == s.size - offset),
                                    crate::text::invalid_response_length()
                                );
                            }
                            loop {
                                retry = true;
                                let Some(chunk) = r.chunk().await.map_err(|e| e.without_url())?
                                else {
                                    break;
                                };
                                retry = false;
                                for b in chunk.chunks(65536) {
                                    self.cancel.check()?;
                                    offset += b.len() as u64;
                                    ensure!(offset <= s.size, crate::text::download_too_large());
                                    file.write_all(b)?;
                                    progress(&s.id, offset, total, attempt);
                                }
                            }
                            retry = false;
                            file.sync_all()?;
                            drop(file);
                            ensure!(
                                offset > 0 && (s.sha.is_empty() || offset == s.size),
                                crate::text::incorrect_download_length()
                            );
                            if !s.sha.is_empty() && !matches(&part, s.size, &s.sha) {
                                reset();
                                bail!(super::models::Failure::Hash);
                            }
                            Ok(())
                        }
                        .await;
                        match step {
                            Ok(()) => {
                                self.cancel.check()?;
                                fs::rename(&part, &dst)?;
                                let _ = fs::remove_file(&tag);
                                return Ok(dst.clone());
                            }
                            Err(_) if retry && !installer && attempt < 3 => {
                                sleep(Duration::from_secs(delay)).await
                            }
                            Err(e) => return Err(e),
                        }
                    }
                    unreachable!()
                },
            )
            .await;
        if result.is_err() && (installer || s.sha.is_empty()) {
            reset();
        }
        result
    }
}
fn valid(s: &str) -> bool {
    (s.starts_with('"') && s.ends_with('"') && s.len() > 1) || httpdate::parse_http_date(s).is_ok()
}

impl FileSpec {
    fn validate(&self, dir: &Path) -> Result<()> {
        directory(dir)?;
        ensure!(
            self.id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && !self.id.starts_with('.')
                && self.sha.bytes().all(|b| b.is_ascii_hexdigit()),
            crate::text::invalid_manifest_id()
        );
        Ok(())
    }
    fn cache_key(&self) -> String {
        format!("{}-{}-{}", self.id, self.size, self.sha)
    }
    pub fn cached(&self, dir: &Path) -> PathBuf {
        dir.join(self.cache_key())
    }
    /// Bytes still to be written, after a complete or partial earlier download.
    pub fn left(&self, dir: &Path) -> u64 {
        let done = self.cached(dir);
        let part = dir.join(format!("{}.part", self.cache_key()));
        let len = |p: &Path| p.metadata().map_or(0, |m| m.len());
        self.size.saturating_sub(len(&done).max(len(&part)))
    }
}
fn response_total(offset: u64, length: Option<u64>, size: u64, private: bool) -> u64 {
    if private {
        length
            .and_then(|len| offset.checked_add(len))
            .unwrap_or(size)
    } else {
        size
    }
}
#[test]
fn resumed_total_includes_prefix() {
    assert_eq!(response_total(80, Some(100), 200, true), 180);
    assert_eq!(response_total(80, None, 200, true), 200);
}
fn authorize(
    q: reqwest::RequestBuilder,
    url: &Url,
    token: Option<&str>,
) -> Result<reqwest::RequestBuilder> {
    if let Some(value) = token {
        ensure!(
            url.origin().ascii_serialization() == "https://huggingface.co",
            crate::text::invalid_authentication_url()
        );
        return Ok(q.bearer_auth(value.trim()));
    }
    Ok(q)
}
#[test]
fn hf_origin_only() {
    let c = Client::builder().no_proxy().build().unwrap();
    let u = Url::parse("https://other.invalid/").unwrap();
    assert!(authorize(c.get(u.clone()), &u, Some("dummy")).is_err());
}
