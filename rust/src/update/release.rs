use super::http::FileSpec;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
pub const API: &str = "https://api.github.com/repos/bluekds/soritype/releases?per_page=30";
const PAGE: &str = "https://github.com/bluekds/soritype/releases/";
pub const LIMIT: u64 = 64 << 20;

pub fn parse(v: &str) -> Option<[u16; 3]> {
    let v = v.trim();
    let mut parts = v.strip_prefix('v').unwrap_or(v).split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let s = parts.next()?;
        if s.len() > 4 || !s.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *n = s.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}
#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub file: FileSpec,
}
pub fn select(bytes: &[u8], current: &str) -> Result<Option<Release>> {
    let current = parse(current).context("지금 버전을 알 수 없습니다")?;
    let list: Value = serde_json::from_slice(bytes).context("GitHub 응답 오류")?;
    let (v, r) = list
        .as_array()
        .context("GitHub 목록 오류")?
        .iter()
        .filter(|r| r["draft"] == false && r["prerelease"] == false)
        .filter_map(|r| Some((parse(r["tag_name"].as_str()?)?, r)))
        .rev()
        .max_by_key(|p| p.0)
        .context("앱 릴리스를 찾지 못했습니다")?;
    if v <= current {
        return Ok(None);
    }
    let version = format!("{}.{}.{}", v[0], v[1], v[2]);
    let id = format!("soritype-update-{version}.exe");
    let asset = r["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == id))
        .with_context(|| format!("새 버전 {version} 의 업데이트 파일이 아직 없습니다"))?;
    let url = asset["browser_download_url"].as_str().unwrap_or("");
    ensure!(
        url.starts_with(&format!("{PAGE}download/"))
            && url.ends_with(&format!("/{id}"))
            && safe(url),
        "업데이트 파일 주소가 이상합니다"
    );
    let size = asset["size"]
        .as_u64()
        .filter(|n| (1..=LIMIT).contains(n))
        .context("업데이트 파일 크기가 이상합니다")?;
    let sha = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        })
        .context("업데이트 파일 지문 오류")?;
    let page = r["html_url"]
        .as_str()
        .filter(|s| s.starts_with(PAGE) && safe(s))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{PAGE}latest"));
    Ok(Some(Release {
        version,
        page,
        file: FileSpec {
            id,
            url: url.into(),
            size,
            sha: sha.into(),
        },
    }))
}
fn safe(s: &str) -> bool {
    !s.contains(['\\', '?', '#'])
        && reqwest::Url::parse(s).is_ok_and(|u| u.as_str().starts_with(PAGE) && u.as_str() == s)
}
