//! Match urllib: environment first, then the current user's manual Internet Options.
//! urllib.request doesn't evaluate PAC scripts or run WPAD.
use reqwest::{Proxy, Url};
use windows_sys::Win32::{Foundation::GlobalFree, Networking::WinHttp::*};

fn rule(config: &str, exceptions: &str) -> Proxy {
    let single_http = config.starts_with("http://");
    let address = if config.contains('=') {
        config
            .split(|c: char| c == ';' || c.is_ascii_whitespace())
            .filter_map(|s| s.split_once('='))
            .find(|(key, _)| key.trim().eq_ignore_ascii_case("https"))
            .map(|(_, v)| v)
            .unwrap_or("")
    } else {
        config
    };
    let url = if address.contains("://") {
        address.trim().into()
    } else {
        format!("http://{}", address.trim())
    };
    let local = exceptions
        .split(|c: char| c == ';' || c.is_ascii_whitespace())
        .any(|s| s.trim().eq_ignore_ascii_case("<local>"));
    let exceptions = exceptions
        .split(|c: char| c == ';' || c.is_ascii_whitespace())
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            regex::escape(s.strip_prefix("https://").unwrap_or(s))
                .replace(r"\*", ".*")
                .replace(r"\?", ".")
        })
        .collect::<Vec<_>>()
        .join("|");
    let bypass = regex::Regex::new(&format!("(?i)^(?:{exceptions})$")).ok();
    Proxy::custom(move |u| {
        let host = u.host_str()?;
        if single_http
            || u.scheme() != "https"
            || local && !host.contains('.')
            || bypass.as_ref().is_some_and(|r| {
                r.is_match(host)
                    || r.is_match(&format!(
                        "{host}:{}",
                        u.port_or_known_default().unwrap_or(443)
                    ))
            })
        {
            return None;
        }
        Url::parse(&url).ok()
    })
}
pub(super) fn configure(b: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let b = b.no_proxy();
    if [
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "FTP_PROXY",
    ]
    .iter()
    .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
    {
        return match std::env::var("HTTPS_PROXY")
            .ok()
            .and_then(|p| Proxy::https(p).ok())
        {
            Some(p) => b.proxy(
                p.no_proxy(
                    std::env::var("NO_PROXY")
                        .ok()
                        .and_then(|s| reqwest::NoProxy::from_string(&s)),
                ),
            ),
            None => b,
        };
    }
    unsafe {
        let mut cfg = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
        if WinHttpGetIEProxyConfigForCurrentUser(&mut cfg) == 0 {
            return b;
        }
        fn take(p: *mut u16) -> String {
            if p.is_null() {
                return String::new();
            }
            unsafe {
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                let value = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                GlobalFree(p.cast());
                value
            }
        }
        let proxy = take(cfg.lpszProxy);
        let bypass = take(cfg.lpszProxyBypass);
        drop(take(cfg.lpszAutoConfigUrl));
        if proxy.is_empty() {
            b.no_proxy()
        } else {
            b.no_proxy().proxy(rule(&proxy, &bypass))
        }
    }
}
#[doc(hidden)]
pub fn fixture(config: &str, exceptions: &str) -> Proxy {
    rule(config, exceptions)
}
