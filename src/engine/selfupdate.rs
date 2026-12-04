//! "Check Updates" for the app itself. New builds are published as GitHub
//! Releases of this repo (by `.github/workflows/release.yml`, whenever the
//! version in Cargo.toml goes up), each carrying `Convertusawa.exe`. Updating
//! downloads that exe, swaps it in for the running one and restarts.

use std::path::PathBuf;
use std::sync::OnceLock;

use super::log_lines::LogSink;
use super::net::{self, DownloadError};
use super::utilities::{Event, Progress, human_size, put_line};

pub const REPO: &str = "markzsanantonio/convertusawa";
pub const ASSET: &str = "Convertusawa.exe";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// "v0.2.10" -> [0, 2, 10]. Anything that is not a number counts as 0.
fn parse(version: &str) -> Vec<u64> {
    version
        .trim()
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.trim().parse().unwrap_or(0))
        .collect()
}

/// Whether `latest` is a higher version than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse(latest), parse(current));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

/// The latest published version, without its "v".
pub fn latest_version() -> Result<String, String> {
    net::latest_release_tag(REPO).map(|tag| tag.trim_start_matches('v').to_owned())
}

/// Some(version) when a newer build is out, None when this one is current.
pub fn check() -> Result<Option<String>, String> {
    let latest = latest_version()?;
    Ok(is_newer(&latest, current_version()).then_some(latest))
}

/// The exe's path as it was at startup - an update renames the running file,
/// after which Windows may report the renamed path.
static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();

fn current_exe() -> Result<PathBuf, String> {
    EXE.get_or_init(|| std::env::current_exe().ok())
        .clone()
        .ok_or_else(|| "cannot find the running exe".to_owned())
}

/// Downloads `version` over the running exe. The old exe is moved aside (a
/// running exe can be renamed but not overwritten) and deleted on the next
/// start. The caller restarts the app afterwards.
pub fn install(
    version: &str,
    log: &LogSink,
    cancel: &Event,
    progress: &Progress,
) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Err("updating is turned off in debug builds - run the release exe".to_owned());
    }

    let exe = current_exe()?;
    let url = format!("https://github.com/{REPO}/releases/download/v{version}/{ASSET}");
    put_line(
        log,
        format!("[UPDATE] Downloading Convertusawa v{version}..."),
    );

    let staged = exe.with_extension("exe.new");
    net::download(&url, &staged, cancel, None, &mut |done, total| {
        let fraction = total.filter(|t| *t > 0).map(|t| done as f32 / t as f32);
        progress.set(
            fraction,
            format!("Downloading v{version}... {}", human_size(done as f64)),
        );
    })
    .map_err(|e| match e {
        DownloadError::Cancelled => "cancelled".to_owned(),
        e => format!("download failed: {e}"),
    })?;

    net::replace_file(&staged, &exe).inspect_err(|_| {
        let _ = std::fs::remove_file(&staged);
    })
}

/// Starts the (new) exe again. The caller closes this window right after.
pub fn restart() -> Result<(), String> {
    let exe = current_exe()?;
    std::process::Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot restart: {e}"))
}

/// Removes what a previous update left behind next to the exe.
pub fn cleanup() {
    if let Ok(exe) = current_exe()
        && let Some(dir) = exe.parent()
    {
        net::remove_old(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(is_newer("0.2.0", "0.1"));
        assert!(!is_newer("0.1.0", "0.1"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }
}
