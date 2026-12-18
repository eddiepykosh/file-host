//! End-to-end tests of the HTTP routes against a temporary share.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use file_host::{Config, app, scan_tree};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

struct Fixture {
    _dir: TempDir,
    config: Config,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let share = root.join("share");
    let write = |rel: &str, body: &[u8]| {
        let path = share.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    };
    write("b.txt", b"0123456789");
    write("A.jpg", b"jpeg");
    write("Docs/report.pdf", b"%PDF-1.4");
    write("Docs/weird #name ?%.txt", b"weird");
    write(".secret", b"hidden");
    write(".git/config", b"hidden");
    fs::create_dir_all(share.join("Empty")).unwrap();
    // A symlink loop must not hang the scan.
    symlink(&share, share.join("Docs/loop")).unwrap();

    fs::create_dir_all(root.join("static/assets")).unwrap();
    fs::write(
        root.join("static/index.html"),
        "<!doctype html><title>Files</title>",
    )
    .unwrap();
    fs::write(root.join("static/assets/app.js"), "// app").unwrap();
    fs::create_dir_all(root.join("images/logos/Home")).unwrap();
    fs::write(root.join("images/logos/Home/Docs.png"), "png").unwrap();
    fs::write(root.join("outside.txt"), "outside").unwrap();

    Fixture {
        config: Config {
            share_dir: share,
            static_dir: root.join("static"),
            images_dir: root.join("images"),
        },
        _dir: dir,
    }
}

async fn get(
    config: &Config,
    uri: &str,
    headers: &[(header::HeaderName, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::get(uri);
    for (name, value) in headers {
        req = req.header(name, *value);
    }
    let res = app(config.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, headers, body)
}

#[tokio::test]
async fn tree_matches_old_scan_php_shape() {
    let f = fixture();
    let (status, headers, body) = get(&f.config, "/api/tree", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    let tree: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(tree["name"], "Home");
    assert_eq!(tree["type"], "folder");
    assert_eq!(tree["path"], "Home");
    let items = tree["items"].as_array().unwrap();
    let names: Vec<&str> = items.iter().map(|i| i["name"].as_str().unwrap()).collect();
    // Case-insensitive order, hidden entries excluded.
    assert_eq!(names, ["A.jpg", "b.txt", "Docs", "Empty"]);
    assert_eq!(
        items[1],
        json!({"name": "b.txt", "type": "file", "path": "Home/b.txt", "size": 10})
    );
    assert_eq!(
        items[3],
        json!({"name": "Empty", "type": "folder", "path": "Home/Empty", "items": []})
    );
    let docs = &items[2];
    assert_eq!(docs["path"], "Home/Docs");
    let doc_names: Vec<&str> = docs["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert_eq!(doc_names, ["loop", "report.pdf", "weird #name ?%.txt"]);
    // The loop folder is listed but not descended into.
    assert_eq!(docs["items"][0]["items"], json!([]));
}

#[tokio::test]
async fn serves_files_with_range_support() {
    let f = fixture();
    let (status, headers, body) = get(&f.config, "/Home/b.txt", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"0123456789");
    assert_eq!(headers[header::ACCEPT_RANGES], "bytes");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");

    let (status, headers, body) =
        get(&f.config, "/Home/b.txt", &[(header::RANGE, "bytes=2-4")]).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, b"234");
    assert_eq!(headers[header::CONTENT_RANGE], "bytes 2-4/10");

    let (status, headers, _) = get(&f.config, "/Home/Docs/report.pdf", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
}

#[tokio::test]
async fn serves_percent_encoded_names() {
    let f = fixture();
    let (status, _, body) = get(&f.config, "/Home/Docs/weird%20%23name%20%3F%25.txt", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"weird");
}

#[tokio::test]
async fn blocks_hidden_files_and_traversal() {
    let f = fixture();
    for uri in [
        "/Home/.secret",
        "/Home/.git/config",
        "/Home/%2esecret",
        "/Home/%2Esecret",
        "/Home/../outside.txt",
        "/Home/%2e%2e/outside.txt",
        "/Home/Docs/%2E%2E/%2E%2E/outside.txt",
        "/images/../outside.txt",
        "/assets/..%2f..%2foutside.txt",
    ] {
        let (status, _, body) = get(&f.config, uri, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_ne!(body, b"outside", "{uri}");
    }
}

#[tokio::test]
async fn does_not_list_directories() {
    let f = fixture();
    for uri in [
        "/Home",
        "/Home/",
        "/Home/Docs",
        "/Home/Docs/",
        "/images/logos/",
    ] {
        let (status, _, _) = get(&f.config, uri, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn serves_ui_assets_logos_and_health() {
    let f = fixture();
    let (status, headers, body) = get(&f.config, "/", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert!(
        headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("script-src 'self'")
    );
    assert!(
        String::from_utf8(body)
            .unwrap()
            .contains("<title>Files</title>")
    );

    assert_eq!(
        get(&f.config, "/assets/app.js", &[]).await.0,
        StatusCode::OK
    );
    assert_eq!(
        get(&f.config, "/images/logos/Home/Docs.png", &[]).await.0,
        StatusCode::OK
    );
    assert_eq!(
        get(&f.config, "/images/logos/Home/Missing.png", &[])
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&f.config, "/index.php", &[]).await.0,
        StatusCode::NOT_FOUND
    );

    let (status, _, body) = get(&f.config, "/healthz", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"ok");
}

#[tokio::test]
async fn tree_reports_unavailable_share() {
    let f = fixture();
    let mut config = f.config.clone();
    config.share_dir = Path::new("/nonexistent/file-host-test").to_path_buf();
    let (status, _, _) = get(&config, "/api/tree", &[]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(scan_tree(&config.share_dir).is_err());
}
