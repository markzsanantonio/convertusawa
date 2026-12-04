//! HTTP: release lookups on GitHub and file downloads with progress, cancel
//! and a minimum-speed guard. Plain HTTPS, no token - every repo it talks to
//! is public.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ureq::{Agent, ResponseExt};

use super::utilities::Event;

const USER_AGENT: &str = concat!("Convertusawa/", env!("CARGO_PKG_VERSION"));

fn agent() -> Agent {
    Agent::config_builder()
        .user_agent(USER_AGENT)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(60 * 60)))
        .build()
        .into()
}

fn describe(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(404) => "HTTP 404 - not found".to_owned(),
        ureq::Error::StatusCode(code) => format!("HTTP {code}"),
        ureq::Error::Timeout(_) => "the connection timed out".to_owned(),
        ureq::Error::HostNotFound => "could not reach the server - are you online?".to_owned(),
        ureq::Error::Io(e) => format!("network error: {e}"),
        other => other.to_string(),
    }
}

/// The tag of a GitHub repo's latest release, e.g. "2026.11.23" or "v2.5.6".
///
/// Reads where `/releases/latest` redirects to rather than calling the API,
/// so it never runs into the API's hourly limit.
pub fn latest_release_tag(repo: &str) -> Result<String, String> {
    let url = format!("https://github.com/{repo}/releases/latest");
    let resp = agent().head(&url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => {
            format!("{repo} has no public releases (is the repository public?)")
        }
        e => describe(e),
    })?;
    let path = resp.get_uri().path().to_owned();

    match path.split_once("/releases/tag/") {
        Some((_, tag)) if !tag.is_empty() => Ok(tag.trim_end_matches('/').to_owned()),
        _ => Err(format!("{repo} has not published a release yet")),
    }
}

#[derive(Debug)]
pub enum DownloadError {
    Cancelled,
    /// Slower than the floor once the grace period was over.
    TooSlow,
    Failed(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DownloadError::Cancelled => f.write_str("cancelled"),
            DownloadError::TooSlow => f.write_str("the download was too slow"),
            DownloadError::Failed(e) => f.write_str(e),
        }
    }
}

/// `dest` with ".part" added - what a download is written to until it is whole.
pub fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// `dest` with ".old" added - where a file that is in use is moved aside.
pub fn old_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".old");
    PathBuf::from(name)
}

/// Puts `new` in place of `dest`. Windows will not delete a running .exe but
/// will rename it, so the current file is moved aside to `.old` first and
/// removed when it can be (now, or by `remove_old` on a later start).
pub fn replace_file(new: &Path, dest: &Path) -> Result<(), String> {
    let old = old_path(dest);
    let _ = std::fs::remove_file(&old);

    if dest.exists() {
        std::fs::rename(dest, &old)
            .map_err(|e| format!("cannot replace {}: {e}", dest.display()))?;
    }

    if let Err(e) = std::fs::rename(new, dest) {
        let _ = std::fs::rename(&old, dest);
        return Err(format!("cannot replace {}: {e}", dest.display()));
    }

    let _ = std::fs::remove_file(&old);
    Ok(())
}

/// Deletes the `.old` copies `replace_file` could not remove at the time.
pub fn remove_old(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        if entry
            .path()
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("old"))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Downloads `url` to `dest`, through a `.part` file renamed once complete,
/// so a cut-off download never looks like a finished one. `progress` gets
/// (bytes so far, total if known). `min_speed` is (bytes per second, grace).
pub fn download(
    url: &str,
    dest: &Path,
    cancel: &Event,
    min_speed: Option<(f64, Duration)>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), DownloadError> {
    let mut resp = agent()
        .get(url)
        .call()
        .map_err(|e| DownloadError::Failed(describe(e)))?;
    let total = resp.body().content_length();
    let part = part_path(dest);

    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| DownloadError::Failed(format!("cannot create {}: {e}", dir.display())))?;
    }

    let result = (|| {
        let mut file = File::create(&part)
            .map_err(|e| DownloadError::Failed(format!("cannot write {}: {e}", part.display())))?;
        let mut reader = resp.body_mut().as_reader();
        let mut buf = vec![0u8; 256 * 1024];
        let mut done: u64 = 0;
        let started = Instant::now();
        let mut last_report = Instant::now() - Duration::from_secs(1);

        loop {
            if cancel.is_set() {
                return Err(DownloadError::Cancelled);
            }

            let n = reader
                .read(&mut buf)
                .map_err(|e| DownloadError::Failed(format!("download cut off: {e}")))?;

            if n == 0 {
                break;
            }

            file.write_all(&buf[..n]).map_err(|e| {
                DownloadError::Failed(format!("cannot write {}: {e}", part.display()))
            })?;
            done += n as u64;

            if last_report.elapsed() >= Duration::from_millis(100) {
                last_report = Instant::now();
                progress(done, total);

                if let Some((floor, grace)) = min_speed {
                    let elapsed = started.elapsed();

                    if elapsed > grace && (done as f64 / elapsed.as_secs_f64()) < floor {
                        return Err(DownloadError::TooSlow);
                    }
                }
            }
        }

        if let Some(total) = total
            && done < total
        {
            return Err(DownloadError::Failed(format!(
                "download cut off at {done} of {total} bytes"
            )));
        }

        progress(done, total);
        file.flush()
            .map_err(|e| DownloadError::Failed(e.to_string()))?;
        Ok(())
    })();

    match result {
        Ok(()) => replace_file(&part, dest).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            DownloadError::Failed(e)
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}
