//! File Host: a read-only web file browser.
//!
//! Routes:
//! - `GET /`            the browser UI (`static/index.html`)
//! - `GET /assets/*`    UI script and stylesheet
//! - `GET /images/*`    background image and custom folder logos
//! - `GET /api/tree`    the whole share as a JSON tree (same shape as the old `scan.php`)
//! - `GET /Home/*`      the shared files themselves (supports Range requests)
//! - `GET /healthz`     liveness check
//!
//! Hidden files (any path segment starting with `.`) are never listed or served.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

/// URL prefix and root folder name the UI expects (kept from the original PHP app).
pub const ROOT_NAME: &str = "Home";

/// Stop descending after this many folder levels (guards against runaway trees).
const MAX_DEPTH: usize = 64;

const CSP: &str = "default-src 'self'; img-src 'self' data:; media-src 'self'; \
                   frame-src 'self'; style-src 'self'; script-src 'self'; \
                   object-src 'none'; base-uri 'none'; form-action 'none'; \
                   frame-ancestors 'self'";

#[derive(Clone, Debug)]
pub struct Config {
    /// Folder whose contents are published under `/Home`.
    pub share_dir: PathBuf,
    /// Folder holding `index.html` and `assets/`.
    pub static_dir: PathBuf,
    /// Folder holding `background.jpg` and `logos/`.
    pub images_dir: PathBuf,
}

/// One node of the JSON tree. Serialises exactly like the old `scan.php`:
/// `{"name","type":"folder","path","items":[...]}` or `{"name","type":"file","path","size"}`.
#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Entry {
    Folder {
        name: String,
        path: String,
        items: Vec<Entry>,
    },
    File {
        name: String,
        path: String,
        size: u64,
    },
}

impl Entry {
    fn name(&self) -> &str {
        match self {
            Entry::Folder { name, .. } | Entry::File { name, .. } => name,
        }
    }
}

/// Scan `root` recursively and return the tree rooted at a folder named `Home`.
pub fn scan_tree(root: &Path) -> std::io::Result<Entry> {
    // Fail loudly if the share itself is unreadable; deeper errors are skipped.
    fs::read_dir(root)?;
    let mut visited = HashSet::new();
    if let Ok(meta) = fs::metadata(root) {
        visited.insert((meta.dev(), meta.ino()));
    }
    Ok(Entry::Folder {
        name: ROOT_NAME.to_string(),
        path: ROOT_NAME.to_string(),
        items: scan_dir(root, ROOT_NAME, &mut visited, 0),
    })
}

fn scan_dir(dir: &Path, rel: &str, visited: &mut HashSet<(u64, u64)>, depth: usize) -> Vec<Entry> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in read.flatten() {
        // Names that are not valid UTF-8 cannot be linked reliably; skip them.
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        // Follow symlinks like the PHP version did (is_dir / is_file).
        let Ok(meta) = fs::metadata(entry.path()) else {
            continue;
        };
        let path = format!("{rel}/{name}");
        if meta.is_dir() {
            // Skip folders already on this branch (symlink loops) and very deep trees.
            let id = (meta.dev(), meta.ino());
            let children = if depth < MAX_DEPTH && visited.insert(id) {
                let children = scan_dir(&entry.path(), &path, visited, depth + 1);
                visited.remove(&id);
                children
            } else {
                Vec::new()
            };
            items.push(Entry::Folder {
                name,
                path,
                items: children,
            });
        } else if meta.is_file() {
            items.push(Entry::File {
                name,
                path,
                size: meta.len(),
            });
        }
    }
    items.sort_by(|a, b| {
        a.name()
            .to_lowercase()
            .cmp(&b.name().to_lowercase())
            .then_with(|| a.name().cmp(b.name()))
    });
    items
}

/// Build the HTTP application.
pub fn app(config: Config) -> Router {
    let config = Arc::new(config);
    let share = ServeDir::new(&config.share_dir).append_index_html_on_directories(false);
    let assets = ServeDir::new(config.static_dir.join("assets"));
    let images = ServeDir::new(&config.images_dir);
    let index = ServeFile::new(config.static_dir.join("index.html"));

    Router::new()
        .route("/api/tree", get(tree))
        .route("/healthz", get(|| async { "ok" }))
        .route_service("/", index)
        .nest_service(&format!("/{ROOT_NAME}"), share)
        .nest_service("/assets", assets)
        .nest_service("/images", images)
        .layer(middleware::from_fn(reject_hidden_paths))
        .layer(header_layer(header::CONTENT_SECURITY_POLICY, CSP))
        .layer(header_layer(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(header_layer(header::REFERRER_POLICY, "no-referrer"))
        .layer(header_layer(header::X_FRAME_OPTIONS, "SAMEORIGIN"))
        .with_state(config)
}

fn header_layer(name: HeaderName, value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::if_not_present(name, HeaderValue::from_static(value))
}

async fn tree(State(config): State<Arc<Config>>) -> Response {
    let root = config.share_dir.clone();
    match tokio::task::spawn_blocking(move || scan_tree(&root)).await {
        Ok(Ok(tree)) => (
            [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
            Json(tree),
        )
            .into_response(),
        Ok(Err(err)) => {
            eprintln!("file-host: cannot read share: {err}");
            (StatusCode::SERVICE_UNAVAILABLE, "share unavailable\n").into_response()
        }
        Err(err) => {
            eprintln!("file-host: scan task failed: {err}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// 404 any request whose path has a segment starting with `.` (raw or
/// percent-encoded). Blocks dotfiles and `..` before any file service runs.
async fn reject_hidden_paths(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_ascii_lowercase();
    if path.contains("/.") || path.contains("/%2e") {
        return StatusCode::NOT_FOUND.into_response();
    }
    next.run(request).await
}
