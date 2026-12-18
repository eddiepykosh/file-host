//! File Host server entry point.
//!
//! Environment (defaults match the container image):
//! - `FILE_HOST_SHARE`   folder to publish          (/srv/files)
//! - `FILE_HOST_STATIC`  UI files                   (/app/static)
//! - `FILE_HOST_IMAGES`  background + folder logos  (/app/images)
//! - `FILE_HOST_PORT`    listen port                (8080)
//! - `FILE_HOST_SHARE_WAIT_SECS` wait before exiting when the share is missing (30)
//!
//! `file-host healthcheck` probes `/healthz` on localhost (for Docker HEALTHCHECK;
//! the image has no shell or curl).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use file_host::{Config, app};

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn port() -> u16 {
    env_or("FILE_HOST_PORT", "8080").parse().unwrap_or(8080)
}

/// True when the share exists and has at least one entry. An unmounted share
/// leaves the path missing or as an empty folder on the host's root disk.
fn share_ready(share: &Path) -> bool {
    std::fs::read_dir(share)
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false)
}

fn healthcheck() -> ExitCode {
    let addr = SocketAddr::from(([127, 0, 0, 1], port()));
    let probe = || -> std::io::Result<bool> {
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream
            .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut buf = [0u8; 16];
        let n = stream.read(&mut buf)?;
        Ok(buf[..n].starts_with(b"HTTP/1.1 200"))
    };
    match probe() {
        Ok(true) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck();
    }

    let config = Config {
        share_dir: PathBuf::from(env_or("FILE_HOST_SHARE", "/srv/files")),
        static_dir: PathBuf::from(env_or("FILE_HOST_STATIC", "/app/static")),
        images_dir: PathBuf::from(env_or("FILE_HOST_IMAGES", "/app/images")),
    };

    // After a host reboot the share can mount after Docker starts this
    // container. Exit (after a pause) so `restart: unless-stopped` starts us
    // again; each start re-binds the mountpoint and sees the share once it is up.
    if !share_ready(&config.share_dir) {
        let wait: u64 = env_or("FILE_HOST_SHARE_WAIT_SECS", "30")
            .parse()
            .unwrap_or(30);
        eprintln!(
            "file-host: {} is missing or empty (share not mounted yet); retrying in {wait}s",
            config.share_dir.display()
        );
        tokio::time::sleep(Duration::from_secs(wait)).await;
        return ExitCode::FAILURE;
    }

    let addr = SocketAddr::from(([0, 0, 0, 0], port()));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("file-host: cannot listen on {addr}: {err}");
            return ExitCode::FAILURE;
        }
    };
    eprintln!(
        "file-host: serving {} on {addr}",
        config.share_dir.display()
    );

    let served = axum::serve(listener, app(config))
        .with_graceful_shutdown(shutdown_signal())
        .await;
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("file-host: server error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut term = signal(SignalKind::terminate()).expect("install SIGTERM handler");
    tokio::select! {
        _ = term.recv() => {},
        _ = tokio::signal::ctrl_c() => {},
    }
}
