//! The programs the YouTube pages drive, kept in `bin\` beside the exe:
//!
//! - **yt-dlp.exe** does the downloading. YouTube changes often and yt-dlp
//!   follows within days, so it is checked for a new release before a
//!   download whenever the last check is older than `AUTO_CHECK_HOURS`.
//! - **deno.exe** is the JavaScript runtime yt-dlp needs to solve YouTube's
//!   player challenges - without one most formats come back 403 or missing.
//! - **ffmpeg.exe / ffprobe.exe** merge video and audio and convert audio.
//!
//! None of them is bundled in the exe: they are fetched from their official
//! GitHub releases on first use, so they can be updated without a new build
//! of this app.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::log_lines::LogSink;
use super::net::{self, DownloadError};
use super::paths::bin_dir;
use super::process::{RunOptions, run_command};
use super::settings;
use super::utilities::{Event, Progress, human_size, put_line};

pub const YTDLP_REPO: &str = "yt-dlp/yt-dlp";
pub const DENO_REPO: &str = "denoland/deno";
const DENO_ASSET: &str = "deno-x86_64-pc-windows-msvc.zip";

/// Tried in order. BtbN's builds are the most current; gyan.dev is the
/// fallback when GitHub is slow.
const FFMPEG_MIRRORS: [(&str, &str); 2] = [
    (
        "BtbN (GitHub)",
        "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
    ),
    (
        "gyan.dev",
        "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
    ),
];
/// A mirror crawling below this after the grace period is dropped for the next one.
const FFMPEG_MIN_SPEED: f64 = 150.0 * 1024.0;
const FFMPEG_GRACE: Duration = Duration::from_secs(20);

/// How stale the last yt-dlp / Deno release check may be before a download
/// checks again.
pub const AUTO_CHECK_HOURS: i64 = 12;

const SETTINGS_PAGE: &str = "tools";
const KEY_FFMPEG_DIR: &str = "ffmpeg_dir";
const KEY_LAST_CHECK: &str = "last_update_check";

const VERSION_TIMEOUT: Duration = Duration::from_secs(30);

pub fn ytdlp_exe() -> PathBuf {
    bin_dir().join("yt-dlp.exe")
}

pub fn deno_exe() -> PathBuf {
    bin_dir().join("deno.exe")
}

/// A folder holds FFmpeg when both programs yt-dlp calls are in it.
fn has_ffmpeg(dir: &Path) -> bool {
    dir.join("ffmpeg.exe").is_file() && dir.join("ffprobe.exe").is_file()
}

/// The folder the user picked with "Locate...", if any.
pub fn custom_ffmpeg_dir() -> Option<PathBuf> {
    settings::get_str(SETTINGS_PAGE, KEY_FFMPEG_DIR)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub fn set_custom_ffmpeg_dir(dir: Option<&Path>) {
    match dir {
        Some(dir) => settings::set(SETTINGS_PAGE, KEY_FFMPEG_DIR, dir.display().to_string()),
        None => settings::remove(SETTINGS_PAGE, KEY_FFMPEG_DIR),
    }
}

/// Where FFmpeg is: the picked folder, then `bin\`, then PATH.
pub fn find_ffmpeg() -> Option<PathBuf> {
    if let Some(dir) = custom_ffmpeg_dir().filter(|d| has_ffmpeg(d)) {
        return Some(dir);
    }

    let bin = bin_dir();

    if has_ffmpeg(&bin) {
        return Some(bin);
    }

    std::env::var_os("PATH")
        .and_then(|path| std::env::split_paths(&path).find(|dir| has_ffmpeg(dir)))
}

/// The first line a program prints for `args`, or None if it will not run.
fn first_line(exe: &Path, args: &[&str]) -> Option<String> {
    if !exe.is_file() {
        return None;
    }

    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let opts = RunOptions {
        timeout: Some(VERSION_TIMEOUT),
        ..Default::default()
    };
    let out = run_command(&exe.to_string_lossy(), &args, &opts).ok()?;

    if out.returncode != 0 {
        return None;
    }

    out.stdout
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

/// "2026.11.23"
pub fn ytdlp_version() -> Option<String> {
    first_line(&ytdlp_exe(), &["--version"])
}

/// "deno 2.5.6 (stable, release, ...)" -> "2.5.6"
pub fn deno_version() -> Option<String> {
    first_line(&deno_exe(), &["--version"])
        .and_then(|l| l.split_whitespace().nth(1).map(str::to_owned))
}

/// "ffmpeg version N-121000-g1234abcd-20251101 Copyright ..." -> "N-121000-g1234abcd-20251101"
pub fn ffmpeg_version(dir: &Path) -> Option<String> {
    first_line(&dir.join("ffmpeg.exe"), &["-version"])
        .and_then(|l| l.split_whitespace().nth(2).map(str::to_owned))
}

/// What is installed, read by running each program - slow enough (a second
/// or two) that screens do it on a thread.
#[derive(Clone, Debug, Default)]
pub struct ToolStatus {
    pub ytdlp: Option<String>,
    pub deno: Option<String>,
    pub ffmpeg: Option<(PathBuf, String)>,
}

impl ToolStatus {
    pub fn detect() -> Self {
        let ffmpeg = find_ffmpeg().map(|dir| {
            let version = ffmpeg_version(&dir).unwrap_or_else(|| "unknown version".to_owned());
            (dir, version)
        });

        ToolStatus {
            ytdlp: ytdlp_version(),
            deno: deno_version(),
            ffmpeg,
        }
    }

    pub fn ready(&self) -> bool {
        self.ytdlp.is_some() && self.deno.is_some() && self.ffmpeg.is_some()
    }

    /// One line for the tools bar on the YouTube pages.
    pub fn summary(&self) -> String {
        let part = |name: &str, v: &Option<String>| match v {
            Some(v) => format!("{name} {v}"),
            None => format!("{name} missing"),
        };
        let ffmpeg = if self.ffmpeg.is_some() {
            "FFmpeg ready".to_owned()
        } else {
            "FFmpeg missing".to_owned()
        };

        format!(
            "{}  \u{b7}  {}  \u{b7}  {ffmpeg}",
            part("yt-dlp", &self.ytdlp),
            part("Deno", &self.deno)
        )
    }
}

/// The paths a download job runs with.
#[derive(Clone, Debug)]
pub struct YtTools {
    pub ytdlp: PathBuf,
    pub deno: Option<PathBuf>,
    pub ffmpeg_dir: PathBuf,
}

/// "v2.5.6" -> "2.5.6"
fn bare(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
}

fn download_reporting(
    url: &str,
    dest: &Path,
    label: &str,
    cancel: &Event,
    progress: &Progress,
    min_speed: Option<(f64, Duration)>,
) -> Result<(), DownloadError> {
    net::download(url, dest, cancel, min_speed, &mut |done, total| {
        let fraction = total.filter(|t| *t > 0).map(|t| done as f32 / t as f32);
        let size = match total {
            Some(total) => format!(
                "{} of {}",
                human_size(done as f64),
                human_size(total as f64)
            ),
            None => human_size(done as f64),
        };
        progress.set(fraction, format!("Downloading {label}... {size}"));
    })
}

/// Downloads the latest yt-dlp.exe. Returns its version.
pub fn install_ytdlp(log: &LogSink, cancel: &Event, progress: &Progress) -> Result<String, String> {
    let tag = net::latest_release_tag(YTDLP_REPO).unwrap_or_else(|_| "latest".to_owned());
    let url = if tag == "latest" {
        format!("https://github.com/{YTDLP_REPO}/releases/latest/download/yt-dlp.exe")
    } else {
        format!("https://github.com/{YTDLP_REPO}/releases/download/{tag}/yt-dlp.exe")
    };
    put_line(log, format!("[INSTALL] Downloading yt-dlp {tag}..."));
    download_reporting(&url, &ytdlp_exe(), "yt-dlp", cancel, progress, None)
        .map_err(|e| format!("yt-dlp download failed: {e}"))?;

    ytdlp_version().ok_or_else(|| "yt-dlp was downloaded but will not run".to_owned())
}

/// Downloads the latest Deno and keeps only deno.exe. Returns its version.
pub fn install_deno(log: &LogSink, cancel: &Event, progress: &Progress) -> Result<String, String> {
    let tag = net::latest_release_tag(DENO_REPO)
        .map_err(|e| format!("cannot look up the latest Deno: {e}"))?;
    let url = format!("https://github.com/{DENO_REPO}/releases/download/{tag}/{DENO_ASSET}");
    let zip = bin_dir().join(DENO_ASSET);
    put_line(log, format!("[INSTALL] Downloading Deno {tag}..."));
    download_reporting(&url, &zip, "Deno", cancel, progress, None)
        .map_err(|e| format!("Deno download failed: {e}"))?;
    progress.set(None, "Unpacking Deno...");
    let unpacked = extract(&zip, &[("deno.exe", "deno.exe")]);
    let _ = std::fs::remove_file(&zip);
    unpacked?;

    deno_version().ok_or_else(|| "Deno was downloaded but will not run".to_owned())
}

/// Downloads FFmpeg into `bin\`, trying each mirror in turn. Returns the version.
pub fn install_ffmpeg(
    log: &LogSink,
    cancel: &Event,
    progress: &Progress,
) -> Result<String, String> {
    let zip = bin_dir().join("ffmpeg-download.zip");
    let mut last_error = String::new();

    for (name, url) in FFMPEG_MIRRORS {
        put_line(log, format!("[INSTALL] Downloading FFmpeg from {name}..."));

        match download_reporting(
            url,
            &zip,
            "FFmpeg",
            cancel,
            progress,
            Some((FFMPEG_MIN_SPEED, FFMPEG_GRACE)),
        ) {
            Ok(()) => {
                progress.set(None, "Unpacking FFmpeg...");
                let unpacked = extract(
                    &zip,
                    &[
                        ("/bin/ffmpeg.exe", "ffmpeg.exe"),
                        ("/bin/ffprobe.exe", "ffprobe.exe"),
                    ],
                );
                let _ = std::fs::remove_file(&zip);

                match unpacked {
                    Ok(()) => {
                        let bin = bin_dir();
                        return Ok(
                            ffmpeg_version(&bin).unwrap_or_else(|| "unknown version".to_owned())
                        );
                    }
                    Err(e) => last_error = e,
                }
            }
            Err(DownloadError::Cancelled) => return Err("cancelled".to_owned()),
            Err(DownloadError::TooSlow) => {
                put_line(
                    log,
                    format!("[WARNING] {name} is too slow, trying the next mirror..."),
                );
                last_error = format!("{name} was too slow");
            }
            Err(e) => {
                put_line(log, format!("[WARNING] {name} failed: {e}"));
                last_error = e.to_string();
            }
        }
    }

    Err(format!(
        "FFmpeg install failed ({last_error}). You can install it yourself with 'winget install Gyan.FFmpeg' and press Locate..."
    ))
}

/// Pulls single files out of a zip into `bin\`. Each pair is (the end of the
/// entry's path inside the zip, the file name to write).
fn extract(zip_path: &Path, wanted: &[(&str, &str)]) -> Result<(), String> {
    let file = std::fs::File::open(zip_path)
        .map_err(|e| format!("cannot open {}: {e}", zip_path.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("the download is not a valid zip: {e}"))?;
    let bin = bin_dir();

    for (suffix, out_name) in wanted {
        let index = (0..archive.len())
            .find(|&i| {
                archive.by_index(i).is_ok_and(|f| {
                    f.name()
                        .is_ok_and(|n| n.replace('\\', "/").ends_with(suffix))
                })
            })
            .ok_or_else(|| format!("{out_name} is not in the download"))?;
        let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut bytes)
            .map_err(|e| format!("cannot unpack {out_name}: {e}"))?;
        let dest = bin.join(out_name);
        let part = net::part_path(&dest);
        std::fs::write(&part, bytes)
            .map_err(|e| format!("cannot write {}: {e}", part.display()))?;
        net::replace_file(&part, &dest)?;
    }

    Ok(())
}

/// Brings yt-dlp and Deno up to their latest releases. Returns a line per
/// tool for the log.
pub fn update_downloaders(
    log: &LogSink,
    cancel: &Event,
    progress: &Progress,
) -> Result<(), String> {
    progress.set(None, "Checking yt-dlp...");
    let latest = net::latest_release_tag(YTDLP_REPO)?;

    match ytdlp_version() {
        Some(v) if v == latest => put_line(log, format!("[INFO] yt-dlp {v} is the latest.")),
        current => {
            let v = install_ytdlp(log, cancel, progress)?;
            let from = current.map(|c| format!(" (was {c})")).unwrap_or_default();
            put_line(log, format!("[SUCCESS] yt-dlp updated to {v}{from}."));
        }
    }

    progress.set(None, "Checking Deno...");
    let latest = net::latest_release_tag(DENO_REPO)?;

    match deno_version() {
        Some(v) if v == bare(&latest) => put_line(log, format!("[INFO] Deno {v} is the latest.")),
        current => {
            let v = install_deno(log, cancel, progress)?;
            let from = current.map(|c| format!(" (was {c})")).unwrap_or_default();
            put_line(log, format!("[SUCCESS] Deno updated to {v}{from}."));
        }
    }

    settings::set(
        SETTINGS_PAGE,
        KEY_LAST_CHECK,
        chrono::Local::now().timestamp(),
    );
    Ok(())
}

fn check_is_due() -> bool {
    let last = settings::get(SETTINGS_PAGE, KEY_LAST_CHECK)
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    chrono::Local::now().timestamp() - last > AUTO_CHECK_HOURS * 3600
}

/// Everything a download needs, installing what is missing and refreshing
/// yt-dlp and Deno when the last check is stale. A failed refresh is only a
/// warning - the installed versions may still work.
pub fn prepare_for_youtube(
    log: &LogSink,
    cancel: &Event,
    progress: &Progress,
) -> Result<YtTools, String> {
    std::fs::create_dir_all(bin_dir())
        .map_err(|e| format!("cannot create {}: {e}", bin_dir().display()))?;

    if ytdlp_version().is_none() {
        let v = install_ytdlp(log, cancel, progress)?;
        put_line(log, format!("[SUCCESS] yt-dlp {v} installed."));
    }

    if deno_version().is_none() {
        match install_deno(log, cancel, progress) {
            Ok(v) => put_line(log, format!("[SUCCESS] Deno {v} installed.")),
            Err(e) if cancel.is_set() => return Err(e),
            Err(e) => put_line(
                log,
                format!("[WARNING] {e} - YouTube downloads may fail without it."),
            ),
        }
    }

    if find_ffmpeg().is_none() {
        let v = install_ffmpeg(log, cancel, progress)?;
        put_line(log, format!("[SUCCESS] FFmpeg {v} installed."));
    }

    if check_is_due() {
        put_line(log, "[UPDATE] Checking yt-dlp and Deno for updates...");

        if let Err(e) = update_downloaders(log, cancel, progress) {
            if cancel.is_set() {
                return Err("cancelled".to_owned());
            }
            put_line(
                log,
                format!(
                    "[WARNING] Update check failed ({e}) - carrying on with the installed versions."
                ),
            );
        }
    }

    let ffmpeg_dir = find_ffmpeg().ok_or_else(|| "FFmpeg is missing".to_owned())?;
    let deno = Some(deno_exe()).filter(|p| p.is_file());

    Ok(YtTools {
        ytdlp: ytdlp_exe(),
        deno,
        ffmpeg_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_tags_lose_their_v() {
        assert_eq!(bare("v2.5.6"), "2.5.6");
        assert_eq!(bare("2026.11.23"), "2026.11.23");
    }

    /// Downloads FFmpeg into bin\ (about 100 MB):
    /// `cargo test live_ffmpeg -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_ffmpeg() {
        let log: LogSink = std::sync::Arc::new(|msg| {
            if let crate::engine::log_lines::LogMsg::Text(t) = msg {
                print!("{t}");
            }
        });
        let version = install_ffmpeg(&log, &Event::new(), &Progress::new()).expect("ffmpeg");
        assert_eq!(
            ffmpeg_version(&bin_dir()).as_deref(),
            Some(version.as_str())
        );
    }
}
