//! YouTube downloads, driven through yt-dlp.exe (see `tools`). The pages hand
//! over pasted links and options; this expands playlists into their videos,
//! then downloads several at once, reporting progress and a line per video.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::log_lines::LogSink;
use super::process::{RunError, RunOptions, kill_tree, run_command, spawn_streaming};
use super::tools::YtTools;
use super::utilities::{Event, Progress, human_duration, put_line};

const CHILD_ENV: [(&str, &str); 2] = [("PYTHONUTF8", "1"), ("PYTHONIOENCODING", "utf-8")];
const EXPAND_TIMEOUT: Duration = Duration::from_secs(300);
/// Marks the line yt-dlp prints once a file is finished: "CVTW|height|path".
const DONE_MARK: &str = "CVTW|";
/// Nested playlists (a channel's Videos / Shorts tabs) are followed this deep.
const MAX_DEPTH: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFormat {
    Mp3,
    M4a,
    Opus,
    Vorbis,
    Wav,
    Flac,
}

impl AudioFormat {
    pub const ALL: [AudioFormat; 6] = [
        Self::Mp3,
        Self::M4a,
        Self::Opus,
        Self::Vorbis,
        Self::Wav,
        Self::Flac,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp3 => "MP3",
            Self::M4a => "M4A",
            Self::Opus => "OPUS",
            Self::Vorbis => "VORBIS",
            Self::Wav => "WAV",
            Self::Flac => "FLAC",
        }
    }

    fn arg(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Opus => "opus",
            Self::Vorbis => "vorbis",
            Self::Wav => "wav",
            Self::Flac => "flac",
        }
    }

    pub fn is_lossless(self) -> bool {
        matches!(self, Self::Wav | Self::Flac)
    }

    /// Only these containers can carry a cover picture.
    pub fn takes_cover(self) -> bool {
        matches!(self, Self::Mp3 | Self::M4a | Self::Opus | Self::Flac)
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|f| f.label().eq_ignore_ascii_case(label))
    }
}

pub const BITRATES: [u32; 6] = [320, 256, 192, 160, 128, 96];
pub const DEFAULT_BITRATE: u32 = 192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mkv,
    Webm,
}

impl Container {
    pub const ALL: [Container; 3] = [Self::Mp4, Self::Mkv, Self::Webm];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mkv => "MKV",
            Self::Webm => "WEBM",
        }
    }

    fn arg(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Webm => "webm",
        }
    }

    /// WebM can hold neither a cover picture nor the usual subtitle formats.
    pub fn takes_extras(self) -> bool {
        self != Self::Webm
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.label().eq_ignore_ascii_case(label))
    }
}

/// Highest resolution to fetch; None is the best there is.
pub const QUALITIES: [Option<u32>; 7] = [
    None,
    Some(2160),
    Some(1440),
    Some(1080),
    Some(720),
    Some(480),
    Some(360),
];
pub const DEFAULT_QUALITY: Option<u32> = Some(1080);

pub fn quality_label(q: Option<u32>) -> String {
    match q {
        None => "Best".to_owned(),
        Some(h) => format!("{h}p"),
    }
}

#[derive(Clone, Debug)]
pub enum Mode {
    Audio {
        format: AudioFormat,
        bitrate: u32,
        cover_art: bool,
        metadata: bool,
    },
    Video {
        quality: Option<u32>,
        container: Container,
        cover_art: bool,
        metadata: bool,
        subtitles: bool,
    },
}

#[derive(Clone, Debug)]
pub struct JobOptions {
    pub mode: Mode,
    pub out_dir: PathBuf,
    /// Skip videos already downloaded to this folder (kept in a list there).
    pub skip_existing: bool,
    /// Put each playlist's videos in a folder named after the playlist.
    pub playlist_folders: bool,
    /// Downloads running at once.
    pub parallel: usize,
}

pub const MAX_PARALLEL: usize = 8;
pub const DEFAULT_PARALLEL: usize = 3;

/// The links in a pasted block: one per line, blank lines and `#` comments
/// ignored, bare video IDs and scheme-less links completed, repeats dropped.
pub fn parse_links(text: &str) -> Vec<String> {
    let mut links: Vec<String> = Vec::new();

    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let is_id = line.len() == 11
            && line
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        let looks_like_host = line
            .split('/')
            .next()
            .is_some_and(|host| host.contains('.') && !host.contains(' '));

        let link = if is_id {
            format!("https://www.youtube.com/watch?v={line}")
        } else if line.contains("://") {
            line.to_owned()
        } else if line.starts_with("www.") || looks_like_host {
            format!("https://{line}")
        } else {
            line.to_owned()
        };

        if !links.contains(&link) {
            links.push(link);
        }
    }

    links
}

/// Whether a link is one video for sure, so it need not be expanded.
fn is_single_video(link: &str) -> bool {
    let lower = link.to_ascii_lowercase();

    if lower.contains("list=") {
        return false;
    }

    lower.contains("youtube.com/watch?")
        || lower.contains("youtu.be/")
        || lower.contains("youtube.com/shorts/")
}

/// The link to download for one entry of a `--flat-playlist` listing.
fn entry_url(entry: &Value) -> Option<String> {
    let field = |name: &str| {
        entry
            .get(name)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };

    if entry.get("_type").and_then(Value::as_str) == Some("url") {
        return field("url");
    }

    field("webpage_url")
        .or_else(|| field("original_url"))
        .or_else(|| field("url"))
}

/// Whether a flat entry is itself a list (a channel tab) to be opened.
fn is_nested_list(entry: &Value) -> bool {
    let ie = entry.get("ie_key").and_then(Value::as_str).unwrap_or("");
    let kind = entry.get("_type").and_then(Value::as_str).unwrap_or("");
    kind == "playlist" || ie == "YoutubeTab"
}

/// One video to download, with its title when the listing gave one.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub url: String,
    pub title: Option<String>,
    /// The subfolder of the save folder it goes in (its playlist's).
    pub folder: Option<String>,
}

/// The videos in a listing, walking nested lists.
fn collect_entries(
    info: &Value,
    out: &mut Vec<Item>,
    tools: &YtTools,
    cancel: &Event,
    depth: usize,
) -> Result<(), String> {
    let Some(entries) = info.get("entries").and_then(Value::as_array) else {
        if let Some(url) = entry_url(info) {
            let title = info.get("title").and_then(Value::as_str).map(str::to_owned);
            out.push(Item {
                url,
                title,
                folder: None,
            });
        }
        return Ok(());
    };

    for entry in entries {
        if entry.get("entries").is_some() {
            collect_entries(entry, out, tools, cancel, depth + 1)?;
        } else if is_nested_list(entry) && depth < MAX_DEPTH {
            if let Some(url) = entry_url(entry) {
                let nested = list(tools, &url, cancel)?;
                collect_entries(&nested, out, tools, cancel, depth + 1)?;
            }
        } else if let Some(url) = entry_url(entry) {
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_owned);
            out.push(Item {
                url,
                title,
                folder: None,
            });
        }
    }

    Ok(())
}

fn base_args(tools: &YtTools) -> Vec<String> {
    let mut args: Vec<String> = ["--ignore-config", "--color", "never"]
        .map(String::from)
        .to_vec();

    if let Some(deno) = &tools.deno {
        args.push("--js-runtimes".into());
        args.push(format!("deno:{}", deno.display()));
    }

    args
}

/// `yt-dlp -J --flat-playlist`: what is behind a link, without downloading.
fn list(tools: &YtTools, url: &str, cancel: &Event) -> Result<Value, String> {
    let mut args = base_args(tools);
    args.extend(["-J", "--flat-playlist", "--no-warnings", url].map(String::from));
    let opts = RunOptions {
        env: CHILD_ENV.to_vec(),
        timeout: Some(EXPAND_TIMEOUT),
        cancel: Some(cancel),
        ..Default::default()
    };

    let out = match run_command(&tools.ytdlp.to_string_lossy(), &args, &opts) {
        Ok(out) => out,
        Err(RunError::Cancelled) => return Err("cancelled".to_owned()),
        Err(RunError::TimedOut) => return Err("timed out reading the link".to_owned()),
        Err(e) => return Err(format!("cannot run yt-dlp: {e:?}")),
    };

    if out.returncode != 0 {
        let combined = format!("{}\n{}", out.stderr, out.stdout);
        return Err(
            last_error(&combined).unwrap_or_else(|| "nothing found at that link".to_owned())
        );
    }

    serde_json::from_str(out.stdout.trim()).map_err(|_| "nothing found at that link".to_owned())
}

/// The videos behind a link: itself, or everything in its playlist / channel.
pub fn expand(
    tools: &YtTools,
    link: &str,
    cancel: &Event,
) -> Result<(Option<String>, Vec<Item>), String> {
    if is_single_video(link) {
        return Ok((
            None,
            vec![Item {
                url: link.to_owned(),
                title: None,
                folder: None,
            }],
        ));
    }

    let info = list(tools, link, cancel)?;
    let mut items = Vec::new();
    collect_entries(&info, &mut items, tools, cancel, 0)?;

    if items.is_empty() {
        return Err("no playable video at that link".to_owned());
    }

    let is_list = info.get("entries").is_some();
    let title = is_list
        .then(|| info.get("title").and_then(Value::as_str).map(str::to_owned))
        .flatten();
    Ok((title, items))
}

/// yt-dlp's `-f` for a video download.
pub fn format_selector(quality: Option<u32>, container: Container) -> String {
    let h = quality
        .map(|h| format!("[height<=?{h}]"))
        .unwrap_or_default();

    if container == Container::Mp4 {
        format!("bestvideo{h}[ext=mp4]+bestaudio[ext=m4a]/bestvideo{h}+bestaudio/best{h}/best")
    } else {
        format!("bestvideo{h}+bestaudio/best{h}/best")
    }
}

/// A playlist's title as a folder name Windows accepts, or None if nothing
/// usable is left of it.
pub fn folder_name(title: &str) -> Option<String> {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut name: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > 100 {
        name = name.chars().take(100).collect();
    }
    let name = name.trim_end_matches(['.', ' ']).trim().to_owned();
    if name.is_empty() || name.chars().all(|c| c == '_') {
        return None;
    }

    // CON, NUL, COM1... cannot be folder names, even with an extension.
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    Some(if reserved { format!("{name}_") } else { name })
}

/// The full command line for downloading one video into `dir`.
pub fn download_args(tools: &YtTools, opts: &JobOptions, dir: &Path, url: &str) -> Vec<String> {
    let mut args = base_args(tools);
    let out_dir = dir.display().to_string();
    let push =
        |args: &mut Vec<String>, items: &[&str]| args.extend(items.iter().map(|s| s.to_string()));

    push(
        &mut args,
        &[
            "--newline",
            "--progress",
            "--no-simulate",
            "--progress-template",
            "download:[dl]%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s",
            "--progress-template",
            "postprocess:[pp]%(progress.postprocessor)s",
            "--print",
            "after_move:CVTW|%(height)s|%(filepath)s",
            "-o",
            "%(title)s.%(ext)s",
            "-P",
            &out_dir,
            "--no-playlist",
            "-N",
            "8",
            "--retries",
            "10",
            "--fragment-retries",
            "10",
            "--file-access-retries",
            "5",
            "--windows-filenames",
            "--trim-filenames",
            "150",
            "--ffmpeg-location",
            &tools.ffmpeg_dir.display().to_string(),
        ],
    );

    if opts.skip_existing {
        // One list per format, so having a song as MP3 doesn't skip its video.
        let ext = match opts.mode {
            Mode::Audio { format, .. } => format.arg(),
            Mode::Video { container, .. } => container.arg(),
        };
        // Kept in the folder the files go to, so a playlist folder fills up
        // even with songs already downloaded on their own.
        let archive = dir
            .join(format!(".downloaded-{ext}.txt"))
            .display()
            .to_string();
        push(
            &mut args,
            &["--download-archive", &archive, "--no-overwrites"],
        );
    } else {
        push(&mut args, &["--force-overwrites"]);
    }

    match &opts.mode {
        Mode::Audio {
            format,
            bitrate,
            cover_art,
            metadata,
        } => {
            push(
                &mut args,
                &["-f", "bestaudio/best", "-x", "--audio-format", format.arg()],
            );

            if !format.is_lossless() {
                push(&mut args, &["--audio-quality", &format!("{bitrate}K")]);
            }
            if *cover_art && format.takes_cover() {
                push(
                    &mut args,
                    &["--embed-thumbnail", "--convert-thumbnails", "jpg"],
                );
            }
            if *metadata {
                push(&mut args, &["--embed-metadata"]);
            }
        }
        Mode::Video {
            quality,
            container,
            cover_art,
            metadata,
            subtitles,
        } => {
            push(
                &mut args,
                &[
                    "-f",
                    &format_selector(*quality, *container),
                    "--merge-output-format",
                    container.arg(),
                ],
            );

            if *metadata {
                push(&mut args, &["--embed-metadata", "--embed-chapters"]);
            }
            if container.takes_extras() {
                if *cover_art {
                    push(
                        &mut args,
                        &["--embed-thumbnail", "--convert-thumbnails", "jpg"],
                    );
                }
                if *subtitles {
                    push(
                        &mut args,
                        &[
                            "--write-subs",
                            "--write-auto-subs",
                            "--sub-langs",
                            "en.*",
                            "--embed-subs",
                        ],
                    );
                }
            }
        }
    }

    push(&mut args, &["--", url]);
    args
}

/// "ERROR: [youtube] abc: Video unavailable. Use --cookies ..." -> "[youtube] abc: Video unavailable"
pub fn clean_error(line: &str) -> String {
    let stripped = strip_ansi(line);
    let mut text = stripped.trim();
    text = text.strip_prefix("ERROR:").unwrap_or(text).trim();

    for cut in ["; Please report this issue", ". Use --", " (caused by "] {
        if let Some(i) = text.find(cut) {
            text = &text[..i];
        }
    }

    text.trim_end_matches('.').trim().to_owned()
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }

    out
}

fn last_error(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .find(|l| strip_ansi(l).trim_start().starts_with("ERROR:"))
        .map(clean_error)
}

/// "[dl]1024|4096|NA|512.0" -> 0.25
fn parse_progress(rest: &str) -> Option<f32> {
    let mut parts = rest.split('|');
    let done: f64 = parts.next()?.trim().parse().ok()?;
    let num = |s: Option<&str>| {
        s.and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|v| *v > 0.0)
    };
    let total = num(parts.next());
    let estimate = num(parts.next());
    let total = total.or(estimate)?;
    Some((done / total).clamp(0.0, 1.0) as f32)
}

/// How far one download is, out of 1. A video is two streams (picture then
/// sound) fetched one after the other, then merged.
struct ItemProgress {
    streams: u32,
    done_streams: u32,
    current: f32,
    post: bool,
}

impl ItemProgress {
    fn new(streams: u32) -> Self {
        Self {
            streams,
            done_streams: 0,
            current: 0.0,
            post: false,
        }
    }

    fn on_download(&mut self, fraction: f32) {
        // A drop back towards 0 is the next stream starting.
        if fraction + 0.5 < self.current {
            self.done_streams = (self.done_streams + 1).min(self.streams - 1);
        }
        self.current = fraction;
    }

    fn value(&self) -> f32 {
        if self.post {
            return 0.97;
        }
        let streams = (self.done_streams as f32 + self.current) / self.streams as f32;
        (streams * 0.95).min(0.95)
    }
}

enum Outcome {
    Saved { path: PathBuf, height: Option<u32> },
    Skipped,
    Failed(String),
    Cancelled,
}

struct Shared<'a> {
    tools: &'a YtTools,
    opts: &'a JobOptions,
    log: &'a LogSink,
    cancel: &'a Event,
    pids: Mutex<Vec<u32>>,
    /// The progress of what each worker is on now.
    current: Mutex<Vec<f32>>,
    finished: AtomicUsize,
    total: usize,
}

fn download_one(shared: &Shared, worker: usize, item: &Item) -> Outcome {
    let dir = match &item.folder {
        Some(folder) => shared.opts.out_dir.join(folder),
        None => shared.opts.out_dir.clone(),
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return Outcome::Failed(format!("cannot create {}: {e}", dir.display()));
    }
    let args = download_args(shared.tools, shared.opts, &dir, &item.url);
    let opts = RunOptions {
        env: CHILD_ENV.to_vec(),
        ..Default::default()
    };

    let mut proc = match spawn_streaming(&shared.tools.ytdlp.to_string_lossy(), &args, &opts) {
        Ok(p) => p,
        Err(e) => return Outcome::Failed(format!("cannot run yt-dlp: {e}")),
    };

    let pid = proc.process.id();
    shared.pids.lock().unwrap().push(pid);

    // Cancel may have come between the check before this download and the
    // pid being listed, and the watcher would have missed it.
    if shared.cancel.is_set() {
        kill_tree(pid);
    }

    let streams = if matches!(shared.opts.mode, Mode::Video { .. }) {
        2
    } else {
        1
    };
    let mut progress = ItemProgress::new(streams);
    let mut saved: Option<(PathBuf, Option<u32>)> = None;
    let mut error: Option<String> = None;

    for line in proc.stdout.by_ref() {
        if let Some(rest) = line.strip_prefix("[dl]") {
            if let Some(f) = parse_progress(rest) {
                progress.on_download(f);
            }
        } else if line.starts_with("[pp]") {
            progress.post = true;
        } else if let Some(rest) = line.strip_prefix(DONE_MARK) {
            let (height, path) = rest.split_once('|').unwrap_or(("NA", rest));
            saved = Some((PathBuf::from(path.trim()), height.trim().parse().ok()));
        } else if strip_ansi(&line).trim_start().starts_with("ERROR:") {
            error = Some(clean_error(&line));
        } else {
            continue;
        }

        shared.current.lock().unwrap()[worker] = progress.value();
    }

    let code = proc.process.wait();
    shared.pids.lock().unwrap().retain(|p| *p != pid);

    if shared.cancel.is_set() {
        return Outcome::Cancelled;
    }

    match (saved, code) {
        (Some((path, height)), 0) => Outcome::Saved { path, height },
        (None, 0) => Outcome::Skipped,
        (_, code) => {
            Outcome::Failed(error.unwrap_or_else(|| format!("yt-dlp stopped with code {code}")))
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// What a batch came to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    pub downloaded: usize,
    pub skipped: usize,
    pub failed: usize,
    pub cancelled: bool,
}

/// Downloads everything behind `links`, `opts.parallel` at a time.
pub fn run(
    tools: &YtTools,
    opts: &JobOptions,
    links: &[String],
    log: &LogSink,
    cancel: &Event,
    progress: &Progress,
) -> Summary {
    let started = Instant::now();
    let mut summary = Summary::default();

    if let Err(e) = std::fs::create_dir_all(&opts.out_dir) {
        put_line(
            log,
            format!("[ERROR] Cannot create {}: {e}", opts.out_dir.display()),
        );
        summary.failed = links.len();
        return summary;
    }

    let mut items: Vec<Item> = Vec::new();

    for (i, link) in links.iter().enumerate() {
        if cancel.is_set() {
            break;
        }
        if !is_single_video(link) {
            progress.set(
                None,
                format!("Reading link {} of {}...", i + 1, links.len()),
            );
        }

        match expand(tools, link, cancel) {
            Ok((Some(title), mut found)) => {
                let folder = opts.playlist_folders.then(|| folder_name(&title)).flatten();
                let into = folder
                    .as_ref()
                    .map(|f| format!(", saving into the \"{f}\" folder"))
                    .unwrap_or_default();
                put_line(
                    log,
                    format!("[INFO] Playlist \"{title}\": {} videos{into}", found.len()),
                );
                for item in &mut found {
                    item.folder = folder.clone();
                }
                items.extend(found);
            }
            Ok((None, found)) => items.extend(found),
            Err(_) if cancel.is_set() => break,
            Err(e) => {
                put_line(log, format!("[ERROR] {link}: {e}"));
                summary.failed += 1;
            }
        }
    }

    // The same video pasted twice is fetched once - per folder, so a song
    // in two playlists lands in both.
    let mut seen = std::collections::HashSet::new();
    items.retain(|item| seen.insert((item.url.clone(), item.folder.clone())));

    if cancel.is_set() {
        summary.cancelled = true;
        return summary;
    }

    let total = items.len();
    let workers = opts.parallel.clamp(1, MAX_PARALLEL).min(total.max(1));

    if total > 0 {
        put_line(
            log,
            format!("[DOWNLOAD] {total} to download, {workers} at a time..."),
        );
    }

    let shared = Shared {
        tools,
        opts,
        log,
        cancel,
        pids: Mutex::new(Vec::new()),
        current: Mutex::new(vec![0.0; workers]),
        finished: AtomicUsize::new(0),
        total,
    };
    let next = AtomicUsize::new(0);
    let counts = Mutex::new(summary);
    let done = Arc::new(AtomicBool::new(false));

    std::thread::scope(|scope| {
        // Ends every running yt-dlp (and the FFmpeg it started) on Cancel.
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                if cancel.wait(Duration::from_millis(200)) {
                    for pid in shared.pids.lock().unwrap().iter() {
                        kill_tree(*pid);
                    }
                    break;
                }
            }
        });

        // Keeps the page's progress bar current.
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                let running: f32 = shared.current.lock().unwrap().iter().sum();
                let finished = shared.finished.load(Ordering::Relaxed);
                let fraction = if shared.total == 0 {
                    0.0
                } else {
                    (finished as f32 + running) / shared.total as f32
                };
                progress.set(
                    Some(fraction.min(1.0)),
                    format!("Downloaded {finished} of {}", shared.total),
                );
                std::thread::sleep(Duration::from_millis(150));
            }
        });

        let handles: Vec<_> = (0..workers)
            .map(|worker| {
                let (shared, next, counts, items) = (&shared, &next, &counts, &items);
                scope.spawn(move || {
                    loop {
                        let index = next.fetch_add(1, Ordering::SeqCst);

                        if index >= shared.total || shared.cancel.is_set() {
                            break;
                        }

                        let item = &items[index];
                        shared.current.lock().unwrap()[worker] = 0.0;
                        let outcome = download_one(shared, worker, item);
                        shared.current.lock().unwrap()[worker] = 0.0;
                        let name = item.title.clone().unwrap_or_else(|| item.url.clone());
                        let mut counts = counts.lock().unwrap();

                        match outcome {
                            Outcome::Saved { path, height } => {
                                counts.downloaded += 1;
                                let mut line = format!("[SUCCESS] Saved {}", file_name(&path));

                                if let (
                                    Mode::Video {
                                        quality: Some(want),
                                        ..
                                    },
                                    Some(got),
                                ) = (&shared.opts.mode, height)
                                    && got < *want
                                {
                                    line.push_str(&format!(" ({got}p - the best available)"));
                                }
                                put_line(shared.log, line);
                            }
                            Outcome::Skipped => {
                                counts.skipped += 1;
                                put_line(
                                    shared.log,
                                    format!("[SKIPPED] {name}: already downloaded before"),
                                );
                            }
                            Outcome::Failed(e) => {
                                counts.failed += 1;
                                put_line(shared.log, format!("[ERROR] {name}: {e}"));
                            }
                            Outcome::Cancelled => counts.cancelled = true,
                        }
                        drop(counts);
                        shared.finished.fetch_add(1, Ordering::Relaxed);
                    }
                })
            })
            .collect();

        for handle in handles {
            let _ = handle.join();
        }
        done.store(true, Ordering::Relaxed);
    });

    let mut summary = counts.into_inner().unwrap();
    summary.cancelled |= cancel.is_set();

    let took = human_duration(started.elapsed().as_secs_f64());
    let head = if summary.cancelled {
        "--- Cancelled"
    } else {
        "--- Finished"
    };
    put_line(
        log,
        format!(
            "{head}: {} downloaded, {} skipped, {} failed in {took} ---",
            summary.downloaded, summary.skipped, summary.failed
        ),
    );
    progress.set(
        Some(1.0),
        if summary.cancelled {
            "Cancelled"
        } else {
            "Done"
        },
    );
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn links_are_completed_and_deduplicated() {
        let text = "  dQw4w9WgXcQ \n\n# a note\nyoutu.be/abc\nwww.youtube.com/watch?v=x\nhttps://youtu.be/abc\nhttps://www.youtube.com/watch?v=dQw4w9WgXcQ\nhello world";
        assert_eq!(
            parse_links(text),
            vec![
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
                "https://youtu.be/abc",
                "https://www.youtube.com/watch?v=x",
                "hello world",
            ]
        );
    }

    #[test]
    fn single_videos_skip_expansion() {
        assert!(is_single_video("https://www.youtube.com/watch?v=abc"));
        assert!(is_single_video("https://youtu.be/abc"));
        assert!(is_single_video("https://www.youtube.com/shorts/abc"));
        assert!(!is_single_video(
            "https://www.youtube.com/watch?v=abc&list=PL1"
        ));
        assert!(!is_single_video(
            "https://www.youtube.com/playlist?list=PL1"
        ));
        assert!(!is_single_video("https://www.youtube.com/@someone"));
    }

    #[test]
    fn flat_entries_pick_their_link() {
        assert_eq!(
            entry_url(&json!({"_type": "url", "url": "u", "webpage_url": "w"})).as_deref(),
            Some("u")
        );
        assert_eq!(
            entry_url(&json!({"webpage_url": "w", "url": "u"})).as_deref(),
            Some("w")
        );
        assert_eq!(
            entry_url(&json!({"original_url": "o", "url": "u"})).as_deref(),
            Some("o")
        );
        assert_eq!(entry_url(&json!({"title": "t"})), None);
    }

    #[test]
    fn playlist_titles_become_safe_folder_names() {
        assert_eq!(folder_name("Nostalgia").as_deref(), Some("Nostalgia"));
        assert_eq!(
            folder_name("AC/DC: Best?  Hits ").as_deref(),
            Some("AC_DC_ Best_ Hits")
        );
        assert_eq!(folder_name("Mix...").as_deref(), Some("Mix"));
        assert_eq!(folder_name("con").as_deref(), Some("con_"));
        assert_eq!(folder_name("COM1.list").as_deref(), Some("COM1.list_"));
        assert_eq!(folder_name("  ??? "), None);
        assert_eq!(
            folder_name("x".repeat(150).as_str()).map(|s| s.len()),
            Some(100)
        );
    }

    #[test]
    fn format_selector_caps_height_and_prefers_mp4_streams() {
        assert_eq!(
            format_selector(Some(1080), Container::Mp4),
            "bestvideo[height<=?1080][ext=mp4]+bestaudio[ext=m4a]/bestvideo[height<=?1080]+bestaudio/best[height<=?1080]/best"
        );
        assert_eq!(
            format_selector(None, Container::Mkv),
            "bestvideo+bestaudio/best/best"
        );
    }

    #[test]
    fn errors_are_trimmed_to_the_point() {
        assert_eq!(
            clean_error(
                "\u{1b}[0;31mERROR:\u{1b}[0m [youtube] abc: Video unavailable. Use --cookies-from-browser to fix"
            ),
            "[youtube] abc: Video unavailable"
        );
        assert_eq!(
            clean_error(
                "ERROR: unable to download video data: HTTP Error 403: Forbidden (caused by <HTTPError 403>)"
            ),
            "unable to download video data: HTTP Error 403: Forbidden"
        );
    }

    #[test]
    fn progress_uses_the_estimate_when_the_total_is_unknown() {
        assert_eq!(parse_progress("50|100|NA|1.0"), Some(0.5));
        assert_eq!(parse_progress("50|NA|200|NA"), Some(0.25));
        assert_eq!(parse_progress("50|NA|NA|NA"), None);
    }

    #[test]
    fn video_progress_spans_both_streams() {
        let mut p = ItemProgress::new(2);
        p.on_download(1.0);
        assert!((p.value() - 0.475).abs() < 1e-4);
        p.on_download(0.0);
        p.on_download(1.0);
        assert!((p.value() - 0.95).abs() < 1e-4);
        p.post = true;
        assert_eq!(p.value(), 0.97);
    }

    /// Installs the tools into bin\ and downloads a real (19 second) video as
    /// MP3 and as MP4. Needs the internet:
    /// `cargo test live_download -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_download() {
        use crate::engine::log_lines::LogMsg;

        let log: LogSink = std::sync::Arc::new(|msg| {
            if let LogMsg::Text(t) = msg {
                print!("{t}");
            }
        });
        let (cancel, progress) = (Event::new(), Progress::new());
        let tools =
            crate::engine::tools::prepare_for_youtube(&log, &cancel, &progress).expect("tools");
        let out = std::env::temp_dir().join("convertusawa_live");
        let _ = std::fs::remove_dir_all(&out);
        let links = vec!["https://www.youtube.com/watch?v=jNQXAC9IVRw".to_owned()];
        let modes = [
            Mode::Audio {
                format: AudioFormat::Mp3,
                bitrate: 320,
                cover_art: true,
                metadata: true,
            },
            Mode::Video {
                quality: Some(360),
                container: Container::Mp4,
                cover_art: true,
                metadata: true,
                subtitles: false,
            },
        ];
        for mode in modes {
            let opts = JobOptions {
                mode,
                out_dir: out.clone(),
                skip_existing: true,
                playlist_folders: true,
                parallel: 2,
            };
            let summary = run(&tools, &opts, &links, &log, &cancel, &progress);
            assert_eq!((summary.downloaded, summary.failed), (1, 0));
        }
        for ext in ["mp3", "mp4"] {
            let found = std::fs::read_dir(&out)
                .unwrap()
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == ext));
            assert!(found, "no .{ext} in {}", out.display());
        }
    }
}
