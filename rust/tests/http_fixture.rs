use anyhow::Result;
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivatePkcs8KeyDer};
use soritype::update::{archive::Stage, http::*, release, state};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
fn tmp() -> Stage {
    Stage::new(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../.cache/tmp")
            .canonicalize()
            .unwrap(),
    )
    .unwrap()
}
struct Server {
    url: String,
    http: Http,
    hits: Arc<Mutex<Vec<String>>>,
}
fn headers(r: &mut impl Read) -> String {
    let mut out = vec![];
    let mut b = [0];
    while out.len() < 16384 && r.read_exact(&mut b).is_ok() {
        out.push(b[0]);
        if out.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    String::from_utf8_lossy(&out).to_ascii_lowercase()
}
// The loopback fixture has no confidential data or PQ interoperability requirement.
#[allow(deprecated)]
fn server(responses: Vec<String>, proxy: bool) -> Server {
    setup(responses, proxy, false)
}
#[allow(deprecated)]
fn setup(responses: Vec<String>, proxy: bool, bypass: bool) -> Server {
    let pair = rcgen::generate_simple_self_signed(vec![
        "127.0.0.1".to_owned(),
        "huggingface.co".into(),
        "cdn.invalid".into(),
    ])
    .unwrap();
    let der = pair.cert.der().clone();
    let tls = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![der.clone()],
                PrivatePkcs8KeyDer::from(pair.signing_key.serialize_der()).into(),
            )
            .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(Mutex::new(Vec::new()));
    let log = hits.clone();
    std::thread::spawn(move || {
        for reply in responses {
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
            if proxy {
                let req = headers(&mut sock);
                log.lock().unwrap().push(req);
                sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .unwrap();
            }
            let mut stream = StreamOwned::new(ServerConnection::new(tls.clone()).unwrap(), sock);
            let request = headers(&mut stream);
            log.lock().unwrap().push(request);
            if reply == "slow" {
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n");
                for _ in 0..100 {
                    if stream.write_all(b"x").is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            } else {
                let _ = stream.write_all(reply.as_bytes());
            }
            let _ = stream.flush();
        }
    });
    let b = builder(4)
        .no_proxy()
        .resolve("huggingface.co", addr)
        .resolve("cdn.invalid", addr)
        .tls_certs_merge([reqwest::Certificate::from_der(&der).unwrap()]);
    let b = if bypass {
        b.proxy(soritype::update::proxy::fixture(
            "https=127.0.0.1:1",
            &format!("<local> https://127.*:{}", addr.port()),
        ))
    } else if proxy {
        b.proxy(soritype::update::proxy::fixture(
            &format!("http=127.0.0.1:1 https={addr}"),
            "<local>;*.invalid",
        ))
    } else {
        b
    };
    Server {
        url: format!("https://{addr}/file"),
        http: Http::fixture(b.build().unwrap()),
        hits,
    }
}
fn response(status: u16, extra: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} status\r\nConnection: close\r\nContent-Length: {}\r\n{extra}\r\n{body}",
        body.len()
    )
}
fn spec(url: String) -> FileSpec {
    FileSpec {
        id: "fixture".into(),
        size: 3,
        url,
        sha: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
    }
}
#[test]
fn fake_installer() -> Result<()> {
    use soritype::update::install;
    for (valid, launch_ok) in [(false, true), (true, false), (true, true)] {
        let folder = tmp();
        fs::write(folder.0.join("soritype-update-previous.exe"), "old")?;
        let s = server(vec![response(200, "", "abc")], false);
        let info = release::Release {
            version: "2.0.0".into(),
            page: "".into(),
            file: FileSpec {
                id: "soritype-update-2.0.0.exe".into(),
                ..spec(s.url)
            },
        };
        let mut started = false;
        let mut done = 0;
        let r = run(install::apply_with(
            &s.http,
            &folder.0,
            &info,
            &mut |_, n, _, _| done = n,
            || valid,
            |p| {
                assert_eq!(fs::read(p)?, b"abc");
                started = true;
                anyhow::ensure!(launch_ok);
                Ok(())
            },
        ));
        assert_eq!(r.is_ok(), valid && launch_ok);
        assert_eq!(started, valid);
        assert_eq!(done, 3);
        assert!(!folder.0.join("soritype-update-previous.exe").exists());
        assert_eq!(folder.0.read_dir()?.count(), 1);
    }
    Ok(())
}
#[test]
fn tls_proxy_and_headers() -> Result<()> {
    let s = server(vec![response(200, "", "abc")], true);
    let b = run(s.http.small(&s.url, None, Duration::from_secs(5)))?;
    assert_eq!(b.unwrap(), b"abc");
    let hits = s.hits.lock().unwrap();
    assert!(hits[0].starts_with("connect "));
    assert!(hits[1].contains(concat!("user-agent: soritype/", env!("CARGO_PKG_VERSION"))));
    Ok(())
}
#[test]
fn proxy_exception_and_redirect() -> Result<()> {
    let s = setup(
        vec![
            response(302, "Location: /next\r\n", ""),
            response(200, "", "abc"),
        ],
        false,
        true,
    );
    assert_eq!(
        run(s.http.small(&s.url, None, Duration::from_secs(4)))?.unwrap(),
        b"abc"
    );
    let hits = s.hits.lock().unwrap();
    assert!(hits[1].starts_with("get /next"));
    Ok(())
}
#[test]
fn https_deadline_and_errors() {
    for reply in [
        response(302, "Location: http://127.0.0.1/x\r\n", ""),
        response(500, "", ""),
        "slow".into(),
        "HTTP/1.1 200 OK\r\nContent-Length: 8388609\r\n\r\n".into(),
    ] {
        let s = server(vec![reply], false);
        let start = Instant::now();
        assert!(run(s.http.small(&s.url, None, Duration::from_millis(500))).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(s.hits.lock().unwrap().len(), 1);
    }
}
#[test]
fn range_retry() -> Result<()> {
    for (status, body, partial) in [
        (206, "bc", "a"),
        (200, "abc", "a"),
        (416, "", "abc"),
        (416, "", "x"),
        (206, "bc", "xx"),
    ] {
        let stage = tmp();
        let mut responses = vec![response(
            status,
            "Content-Range: bytes 1-2/3\r\nETag: \"ok\"\r\n",
            body,
        )];
        if partial.starts_with('x') {
            responses.push(response(200, "", "abc"));
        }
        let s = server(responses, false);
        let f = spec(s.url);
        let key = format!("fixture-3-{}", f.sha);
        fs::write(stage.0.join(format!("{key}.part")), partial)?;
        fs::write(stage.0.join(format!("{key}.validator")), "\"ok\"")?;
        let p = run(s
            .http
            .fetch(&f, &stage.0, None, false, &mut |_, _, _, _| {}))?;
        assert_eq!(fs::read(p)?, b"abc");
        let hits = s.hits.lock().unwrap();
        assert!(
            hits[0].contains(&format!("range: bytes={}-", partial.len()))
                && hits[0].contains("if-range: \"ok\"")
        );
        if partial.starts_with('x') {
            assert!(!hits[1].contains("range:"));
        }
    }
    Ok(())
}
#[test]
fn retry_cancel_and_installer_cleanup() -> Result<()> {
    let s = server(
        vec![
            response(429, "Retry-After: 1\r\n", ""),
            response(500, "", ""),
            response(200, "", "abc"),
        ],
        false,
    );
    let dir = tmp();
    let mut tries = vec![];
    run(s
        .http
        .fetch(&spec(s.url), &dir.0, None, false, &mut |_, n, _, a| {
            if n == 0 {
                tries.push(a)
            }
        }))?;
    assert_eq!(tries, [0, 1, 2]);
    for body in ["ab", "abcd", "abd", "abc"] {
        let dir = tmp();
        let s = server(vec![response(200, "", body)], false);
        assert!(
            run(s
                .http
                .fetch(
                    &spec(s.url),
                    &dir.0,
                    None,
                    true,
                    &mut |_, n, _, _| if n > 0 && body == "abc" {
                        s.http.cancel.stop()
                    }
                ))
            .is_err()
        );
        assert_eq!(dir.0.read_dir()?.count(), 0);
    }
    Ok(())
}
#[test]
#[ignore = "--live: GitHub release list GET only"]
fn live() -> Result<()> {
    let v = run(async {
        state::latest(&Http::new(15, Cancel::default())?, release::API, "0.0.0").await
    })?
    .unwrap();
    println!("{} {}", v.version, v.file.size);
    Ok(())
}

#[test]
fn private_retry_and_cached_file() -> Result<()> {
    let dir = tmp();
    let s = server(
        vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nETag: \"a\"\r\nConnection: close\r\n\r\na"
                .into(),
            response(200, "", "abc"),
        ],
        false,
    );
    let mut file = spec(s.url);
    file.sha.clear();
    file.size = 1 << 30;
    let path = run(s
        .http
        .fetch(&file, &dir.0, None, false, &mut |_, _, _, _| {}))?;
    assert_eq!(std::fs::read(path)?, b"abc");
    assert_eq!(s.hits.lock().unwrap().len(), 2);
    assert!(s.hits.lock().unwrap().iter().all(|s| !s.contains("range:")));
    let file = spec(String::new());
    std::fs::write(file.cached(&dir.0), "abc")?;
    run(s
        .http
        .fetch(&file, &dir.0, None, false, &mut |_, _, _, _| {}))?;
    Ok(())
}

#[test]
fn release_preserves_policy_errors() {
    let s = server(
        vec![response(302, "Location: http://127.0.0.1/x\r\n", "")],
        false,
    );
    let err = run(soritype::update::state::latest(&s.http, &s.url, "0.0.0")).unwrap_err();
    assert!(err.to_string().contains("HTTPS"));
}

#[test]
fn public_hf_success() -> Result<()> {
    let stage = tmp();
    let s = server(vec![response(200, "", "abc")], false);
    let file = spec(format!("{}/github", s.url));
    let path = run(s.http.fetch_public(
        &file,
        Some(format!("{}/hf", s.url)),
        &stage.0,
        &mut |_, _, _, _| {},
    ))?;
    assert_eq!(fs::read(path)?, b"abc");
    let hits = s.hits.lock().unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].starts_with("get /file/hf "));
    Ok(())
}

#[test]
fn public_hf_fallback() -> Result<()> {
    for mut replies in [
        vec![response(404, "", "")],
        vec![response(503, "", ""); 4],
        vec![response(200, "", "<html>")],
        vec![response(200, "ETag: \"bad\"\r\n", "bad")],
        vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nETag: \"bad\"\r\n\r\nx".into(),
            response(404, "", ""),
        ],
    ] {
        let stage = tmp();
        replies.push(response(200, "", "abc"));
        let count = replies.len();
        let s = server(replies, false);
        let file = spec(format!("{}/github", s.url));
        let mut events = vec![];
        let path = run(s.http.fetch_public(
            &file,
            Some(format!("{}/hf", s.url)),
            &stage.0,
            &mut |id, n, total, _| {
                assert_eq!((id, total), ("fixture", 3));
                events.push(n);
            },
        ))?;
        assert_eq!(fs::read(path)?, b"abc");
        assert!(events.is_sorted());
        assert_eq!(events.pop(), Some(3));
        assert!(!events.contains(&3));
        let hits = s.hits.lock().unwrap();
        assert_eq!(hits.len(), count);
        let (github, hf) = hits.split_last().unwrap();
        assert!(hf.iter().all(|r| r.starts_with("get /file/hf ")));
        if count == 3 {
            assert!(hf[1].contains("range: bytes=1-"));
        }
        assert!(github.starts_with("get /file/github "));
        assert!(!github.contains("range:"));
        assert_eq!(fs::read_dir(&stage.0)?.count(), 1);
    }
    Ok(())
}

#[test]
fn public_hf_cancel_file() -> Result<()> {
    let stage = tmp();
    let cancel = stage.0.join("cancel");
    let mut s = server(vec![response(200, "", "bad")], false);
    s.http.cancel = Cancel::with_file(cancel.clone());
    let file = spec(format!("{}/github", s.url));
    let result = run(s.http.fetch_public(
        &file,
        Some(format!("{}/hf", s.url)),
        &stage.0,
        &mut |_, n, _, _| {
            if n > 0 {
                fs::write(&cancel, "").unwrap();
            }
        },
    ));
    assert!(result.is_err());
    assert!(s.http.cancel.check().is_err());
    assert_eq!(s.hits.lock().unwrap().len(), 1);
    Ok(())
}

#[test]
fn private_origin_and_errors() -> Result<()> {
    let s = server(
        vec![
            response(307, "Location: /api/resolve-cache/model\r\n", ""),
            response(302, "Location: https://cdn.invalid/file\r\n", ""),
            response(302, "Location: https://huggingface.co/back\r\n", ""),
            response(200, "", "zip"),
            response(401, "", ""),
            response(404, "", ""),
        ],
        false,
    );
    let url = "https://huggingface.co/fixture/model/resolve/main/onnx/int8.zip";
    assert_eq!(run(s.http.model_bytes(url, Some("dummy")))?, Some(3));
    let err = run(s.http.model_bytes(url, Some("dummy")))
        .unwrap_err()
        .to_string();
    assert!(err.contains("401") && !err.contains("dummy"));
    assert_eq!(run(s.http.model_bytes(url, None))?, None);
    s.http.cancel.stop();
    assert!(run(s.http.model_bytes(url, None)).is_err());
    let hits = s.hits.lock().unwrap();
    assert_eq!(hits.len(), 6);
    assert!(hits[0].starts_with("head "));
    assert!(hits[0].contains("authorization: bearer dummy"));
    assert!(hits[1].contains("authorization: bearer dummy"));
    assert!(!hits[2].contains("authorization"));
    assert!(!hits[5].contains("authorization"));
    assert!(!hits[3].contains("authorization"));
    Ok(())
}
#[test]
fn private_sum_mismatch() -> Result<()> {
    use soritype::{
        config::ModelSize,
        runtime::Device,
        update::models::{Failure, Fetch, Private},
    };
    let t = tmp();
    fs::write(t.0.join("silero_vad.onnx"), "fake")?;
    let s = server(
        vec![
            response(200, "", &format!("{}  onnx/int8.zip", "0".repeat(64))),
            response(200, "", "bad zip"),
        ],
        false,
    );
    let job = Fetch {
        models: &t.0,
        runtime: &t.0,
        device: Device::Cpu,
        size: ModelSize::Standard,
        private: Some(Private {
            repo: "owner/test".into(),
            revision: "main".into(),
            token: Some("dummy".into()),
        }),
    };
    let e = run(job.download(&s.http, &mut |_, _, _, _| {})).unwrap_err();
    assert!(
        matches!(e.downcast_ref::<Failure>(), Some(Failure::Hash)),
        "{e}"
    );
    assert!(!t.0.join("int8").exists());
    Ok(())
}

#[test]
fn translation_package() -> Result<()> {
    use soritype::update::{
        archive::{Member, Pack},
        translator::Package,
    };
    use zip::{ZipWriter, write::SimpleFileOptions};
    let dir = tmp();
    let root = dir.0.join("translator");
    let cache = root.join("cache");
    fs::create_dir_all(&cache)?;
    let archive = dir.0.join("test.zip");
    let mut z = ZipWriter::new(fs::File::create_new(&archive)?);
    for name in ["server.dll", "unused.exe"] {
        z.start_file(name, SimpleFileOptions::default())?;
        z.write_all(b"abc")?
    }
    z.finish()?;
    let s = server(vec![response(200, "", "abc")], false);
    let file = FileSpec {
        id: "binary".into(),
        url: s.url.clone(),
        sha: hash(&archive)?,
        size: archive.metadata()?.len(),
    };
    fs::rename(&archive, file.cached(&cache))?;
    let model = spec(s.url);
    let pack = Package {
        server: Pack {
            file,
            members: vec![Member {
                name: "server.dll".into(),
                to: "server.dll".into(),
                size: 3,
                sha: model.sha.clone(),
            }],
        },
        files: vec![model],
    };
    let copy = dir.0.join("copy.zip");
    fs::copy(pack.server.file.cached(&cache), &copy)?;
    assert_eq!(
        (pack.server.file.left(&cache), pack.files[0].left(&cache)),
        (0, 3)
    );
    let get = |have| run(pack.download(&root, &s.http, &Cancel::default(), have, |_| {}));
    get([false; 2])?;
    assert_eq!(fs::read(root.join("hy-mt3-1.8b/fixture"))?, b"abc");
    // A damaged server folder does not download the model again.
    fs::remove_file(root.join("b13368/server.dll"))?;
    fs::rename(copy, pack.server.file.cached(&cache))?;
    get([false, true])?;
    assert_eq!(fs::read(root.join("hy-mt3-1.8b/fixture"))?, b"abc");
    assert!(root.join("b13368/server.dll").exists() && !root.join("b13368/unused.exe").exists());
    assert!(!pack.server.file.cached(&cache).exists());
    assert_eq!(s.hits.lock().unwrap().len(), 1);
    Ok(())
}
