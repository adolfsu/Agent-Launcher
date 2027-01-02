use super::*;
use ed25519_dalek::{Signer, SigningKey};
use std::{io::Read, net::TcpListener, thread};

#[test]
#[ignore = "run after npm run release:prepare"]
fn prepared_release_matches_the_embedded_key_and_both_executables() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../release-manifests");
    let current: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("current.json")).unwrap()).unwrap();
    let batch = current["batch"].as_str().unwrap();
    assert!(batch.starts_with(&format!("v{}-", env!("CARGO_PKG_VERSION"))));
    assert_eq!(Path::new(batch).components().count(), 1);
    let dir = dir.join(batch);
    let primary = std::fs::read(dir.join("cnb/latest.json")).unwrap();
    assert_eq!(
        primary,
        std::fs::read(dir.join("github/latest.json")).unwrap()
    );
    let release = verify_manifest(&primary, embedded_key()).unwrap();
    assert_eq!(release.version, env!("CARGO_PKG_VERSION"));
    for source in ["cnb", "github"] {
        let bytes = std::fs::read(dir.join(source).join(&release.filename)).unwrap();
        let offset = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
        let sections =
            u16::from_le_bytes(bytes[offset + 6..offset + 8].try_into().unwrap()) as usize;
        let headers = offset
            + 24
            + u16::from_le_bytes(bytes[offset + 20..offset + 22].try_into().unwrap()) as usize;
        let key = bytes[headers..]
            .as_chunks::<40>()
            .0
            .iter()
            .take(sections)
            .find(|s| &s[..8] == b".alkey\0\0")
            .unwrap();
        let start = u32::from_le_bytes(key[20..24].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(key[8..12].try_into().unwrap()) as usize;
        assert_eq!(&bytes[start..start + len], KEY_BYTES);
        assert_eq!(bytes.len() as u64, release.size);
        assert_eq!(hex::encode(Sha256::digest(bytes)), release.sha256);
    }
    // 0.8.2 is the first portable release with this signing key. Exercise the
    // production update path with the actual signed manifest and binary on loopback.
    tauri::async_runtime::block_on(async {
        let bytes = std::fs::read(dir.join("cnb").join(&release.filename)).unwrap();
        let (base, worker) = server(vec![(200, primary), (200, bytes)]);
        let cli = local_client();
        let mut pending = None;
        let result = check_sources(
            &cli,
            &Version::new(0, 8, 2),
            &mut pending,
            |_| format!("{base}/latest.json"),
            embedded_key(),
        )
        .await
        .unwrap();
        assert!(result.available);
        let (source, update) = pending.unwrap();
        assert_eq!(source, Source::Cnb);
        assert_eq!(update.version, release.version);
        let tmp = tempfile::tempdir().unwrap();
        let file = download_mirrors(
            &cli,
            source,
            &update,
            tmp.path(),
            |_| format!("{base}/{}", update.filename),
            |_, _, _| {},
        )
        .await
        .unwrap();
        assert_eq!(file.as_file().metadata().unwrap().len(), update.size);
        assert_eq!(
            worker.join().unwrap(),
            ["/latest.json", "/agent-launcher.exe"]
        );
    });
}

// The production client only permits HTTPS; these fixtures never leave loopback.
fn server(replies: Vec<(u16, Vec<u8>)>) -> (String, thread::JoinHandle<Vec<String>>) {
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", tcp.local_addr().unwrap());
    let worker = thread::spawn(move || {
        let mut paths = vec![];
        for (status, body) in replies {
            let (mut connection, _) = tcp.accept().unwrap();
            let mut request = vec![0; 4096];
            let bytes = connection.read(&mut request).unwrap();
            paths.push(
                String::from_utf8_lossy(&request[..bytes])
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .to_owned(),
            );
            write!(
                connection,
                "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            connection.write_all(&body).unwrap();
        }
        paths
    });
    (addr, worker)
}
fn signed(asset: &[u8], version: &str) -> (Vec<u8>, String) {
    let key = SigningKey::from_bytes(&[7; 32]); // test key only
    let payload = serde_json::json!({"product":PRODUCT,"platform":"windows-x86_64","filename":"agent-launcher.exe",
        "size":asset.len(),"sha256":hex::encode(Sha256::digest(asset)),"version":version,"notes":"说明","pub_date":"2026-12-05T00:00:00Z"}).to_string();
    let sig = hex::encode(key.sign(payload.as_bytes()).to_bytes());
    (
        serde_json::to_vec(&serde_json::json!({"schema":1,"payload":payload,"signature":sig}))
            .unwrap(),
        hex::encode(key.verifying_key().to_bytes()),
    )
}
fn local_client() -> Client {
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap()
}

#[test]
fn signed_update_uses_same_asset_on_fallback_and_rejects_corruption() {
    tauri::async_runtime::block_on(async {
        let bytes = b"sample executable";
        let (manifest, key) = signed(bytes, "1.2.3");
        let (base, server) = server(vec![
            (503, vec![]),
            (200, manifest),
            (200, b"short".to_vec()),
            (200, bytes.to_vec()),
            (200, vec![0; bytes.len()]),
        ]);
        let cli = local_client();
        let mut pending = None;
        let result = check_sources(
            &cli,
            &Version::new(1, 0, 0),
            &mut pending,
            |s| format!("{base}/{}/latest.json", s.name()),
            &key,
        )
        .await
        .unwrap();
        assert!(result.available && result.fallback_notice.is_some());
        let (source, release) = pending.unwrap();
        assert_eq!(source, Source::Github);
        let temp = tempfile::tempdir().unwrap();
        let urls = |s: Source| format!("{base}/{}/{}", s.name(), release.version);
        let mut progress = Vec::new();
        let file = download_mirrors(&cli, source, &release, temp.path(), urls, |s, stage, _| {
            progress.push((s, stage))
        })
        .await
        .unwrap();
        assert_eq!(std::fs::read(file.path()).unwrap(), bytes);
        assert_eq!(progress.last(), Some(&(Source::Cnb, "verifying")));
        assert!(
            download_mirrors(&cli, source, &release, temp.path(), urls, |_, _, _| {})
                .await
                .unwrap_err()
                .contains("校验失败")
        );
        assert_eq!(
            server.join().unwrap(),
            [
                "/CNB/latest.json",
                "/GitHub/latest.json",
                "/GitHub/1.2.3",
                "/CNB/1.2.3",
                "/GitHub/1.2.3"
            ]
        );
    });
}
#[test]
fn invalid_signature_stops_checks_and_older_versions_do_not_install() {
    tauri::async_runtime::block_on(async {
        let (manifest, key) = signed(b"x", "1.2.3");
        let forged = String::from_utf8(manifest.clone())
            .unwrap()
            .replace("1.2.3", "9.9.9")
            .into_bytes();
        let (base, server) = server(vec![
            (200, forged),
            (200, manifest),
            (404, vec![]),
            (503, vec![]),
        ]);
        let mut pending = None;
        let cli = local_client();
        let urls = |s: Source| format!("{base}/{}", s.name());
        let current = Version::new(2, 0, 0);
        assert!(check_sources(&cli, &current, &mut pending, urls, &key)
            .await
            .unwrap_err()
            .contains("签名验证失败"));
        assert!(
            !check_sources(&cli, &current, &mut pending, urls, &key)
                .await
                .unwrap()
                .available
        );
        assert!(pending.is_none());
        let error = check_sources(&cli, &current, &mut pending, urls, &key)
            .await
            .unwrap_err();
        assert!(error.contains("404") && error.contains("503"));
        assert_eq!(server.join().unwrap(), ["/CNB", "/CNB", "/CNB", "/GitHub"]);
    });
}
