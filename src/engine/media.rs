//! The music and video libraries: finding the files in a set of folders and
//! reading what the players show about each - title, artist, length and a
//! small picture. No UI here; the scan runs on a thread and streams results.

use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crossbeam_channel::Sender;
use lofty::picture::PictureType;
use lofty::prelude::*;

use super::process::CREATE_NO_WINDOW;
use super::tools;
use super::utilities::Event;

pub const AUDIO_EXTENSIONS: [&str; 9] = [
    "mp3", "m4a", "aac", "flac", "wav", "ogg", "oga", "opus", "weba",
];
pub const VIDEO_EXTENSIONS: [&str; 7] = ["mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv"];

/// How deep below each library folder files are looked for.
const MAX_DEPTH: usize = 6;
/// Library thumbnails are scaled to fit this square.
pub const THUMB_SIZE: u32 = 160;
/// The now-playing cover is scaled to fit this square.
pub const COVER_SIZE: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Audio,
    Video,
}

impl MediaKind {
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            MediaKind::Audio => &AUDIO_EXTENSIONS,
            MediaKind::Video => &VIDEO_EXTENSIONS,
        }
    }

    pub fn matches(self, path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.extensions().iter().any(|x| x.eq_ignore_ascii_case(e)))
    }
}

/// Straight (not premultiplied) RGBA pixels.
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct MediaItem {
    pub path: PathBuf,
    /// The title tag, or the file name without its extension.
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<Duration>,
    pub size: u64,
    pub modified: SystemTime,
    pub thumb: Option<Arc<Picture>>,
}

impl MediaItem {
    /// "MP3", "MKV"...
    pub fn format(&self) -> String {
        self.path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_uppercase()
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// What a scan sends back, in this order: every file found (so entries for
/// deleted files can be dropped straight away), then the details of each file
/// that is new or has changed, then `Done`.
pub enum ScanMsg {
    Found(Vec<PathBuf>),
    Item(Box<MediaItem>),
    Done,
}

/// Every matching file under `folders`, each once, skipping hidden files and
/// the downloaders' `.part` leftovers.
pub fn list_files(kind: MediaKind, folders: &[PathBuf]) -> Vec<(PathBuf, SystemTime, u64)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for folder in folders {
        walk(kind, folder, 0, &mut seen, &mut out);
    }

    out
}

fn walk(
    kind: MediaKind,
    dir: &Path,
    depth: usize,
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<(PathBuf, SystemTime, u64)>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };

        if meta.is_dir() {
            if depth < MAX_DEPTH {
                walk(kind, &path, depth + 1, seen, out);
            }
        } else if kind.matches(&path) {
            let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen.insert(key) {
                out.push((
                    path,
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    meta.len(),
                ));
            }
        }
    }
}

/// Lists `folders`, then reads every file not already in `known` (or changed
/// since), sending the results down `tx`. Stops early once `cancel` is set or
/// the receiver is gone.
pub fn scan(
    kind: MediaKind,
    folders: &[PathBuf],
    known: &HashMap<PathBuf, SystemTime>,
    tx: &Sender<ScanMsg>,
    cancel: &Event,
) {
    let files = list_files(kind, folders);
    if tx
        .send(ScanMsg::Found(
            files.iter().map(|(p, _, _)| p.clone()).collect(),
        ))
        .is_err()
    {
        return;
    }

    let ffmpeg = if kind == MediaKind::Video {
        tools::find_ffmpeg().map(|dir| dir.join("ffmpeg.exe"))
    } else {
        None
    };

    for (path, modified, size) in files {
        if cancel.is_set() {
            return;
        }
        if known.get(&path) == Some(&modified) {
            continue;
        }
        let item = read_item(kind, &path, modified, size, ffmpeg.as_deref());
        if tx.send(ScanMsg::Item(Box::new(item))).is_err() {
            return;
        }
    }

    let _ = tx.send(ScanMsg::Done);
}

fn read_item(
    kind: MediaKind,
    path: &Path,
    modified: SystemTime,
    size: u64,
    ffmpeg: Option<&Path>,
) -> MediaItem {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut item = MediaItem {
        path: path.to_path_buf(),
        title: stem,
        artist: None,
        album: None,
        duration: None,
        size,
        modified,
        thumb: None,
    };

    if let Ok(file) = lofty::read_from_path(path) {
        let duration = file.properties().duration();
        if !duration.is_zero() {
            item.duration = Some(duration);
        }

        if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
            let clean = |s: Option<std::borrow::Cow<str>>| {
                s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
            };
            // A video's title tag is often a channel's upload title; the file
            // name yt-dlp wrote is the same text, so either reads fine.
            if let Some(title) = clean(tag.title()) {
                item.title = title;
            }
            item.artist = clean(tag.artist());
            item.album = clean(tag.album());
            item.thumb = cover_bytes(tag)
                .and_then(|bytes| decode_picture(bytes, THUMB_SIZE))
                .map(Arc::new);
        }
    }

    if item.duration.is_none()
        && let Some(ffprobe) = ffmpeg.map(|f| f.with_file_name("ffprobe.exe"))
    {
        item.duration = probe_duration(&ffprobe, path);
    }

    if item.thumb.is_none()
        && kind == MediaKind::Video
        && let Some(ffmpeg) = ffmpeg
    {
        item.thumb = grab_frame(ffmpeg, path, item.duration).map(Arc::new);
    }

    item
}

/// The front cover if there is one, otherwise the first picture.
fn cover_bytes(tag: &lofty::tag::Tag) -> Option<&[u8]> {
    let pictures = tag.pictures();
    pictures
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures.first())
        .map(|p| p.data())
}

/// Decodes a JPEG/PNG/WebP and scales it to fit `max` x `max`.
pub fn decode_picture(bytes: &[u8], max: u32) -> Option<Picture> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max || img.height() > max {
        img.resize(max, max, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(Picture {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// The full-size cover of an audio file, for the now-playing card.
pub fn read_cover(path: &Path) -> Option<Picture> {
    let file = lofty::read_from_path(path).ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    decode_picture(cover_bytes(tag)?, COVER_SIZE)
}

/// A frame a little way into a video, for files with no embedded thumbnail.
fn grab_frame(ffmpeg: &Path, path: &Path, duration: Option<Duration>) -> Option<Picture> {
    let at = duration.map_or(3.0, |d| (d.as_secs_f64() * 0.1).min(30.0));
    let out = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-ss", &format!("{at:.2}"), "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={THUMB_SIZE}:-2"),
            "-f",
            "image2pipe",
            "-c:v",
            "png",
            "-",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.is_empty() {
        return None;
    }
    decode_picture(&out.stdout, THUMB_SIZE)
}

/// The length of a file lofty cannot read (WebM, MKV, AVI...).
fn probe_duration(ffprobe: &Path, path: &Path) -> Option<Duration> {
    let out = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let secs: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    (secs.is_finite() && secs > 0.0).then(|| Duration::from_secs_f64(secs))
}

/// 245s -> "4:05", 3725s -> "1:02:05".
pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Opens a file in the program Windows has for it.
pub fn open_with_default(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("{} no longer exists", path.display()));
    }
    Command::new("explorer")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Opens Explorer with the file selected.
pub fn show_in_folder(path: &Path) {
    let _ = Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_reads_like_a_player() {
        assert_eq!(clock(Duration::from_secs(5)), "0:05");
        assert_eq!(clock(Duration::from_secs(245)), "4:05");
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn listing_keeps_kinds_apart_and_skips_partials() {
        let dir = std::env::temp_dir().join("convertusawa_media_list");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for name in [
            "a.mp3",
            "sub/b.FLAC",
            "c.mp4",
            "d.mp3.part",
            ".hidden.mp3",
            "e.txt",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }

        let names = |kind| {
            let mut v: Vec<String> = list_files(kind, &[dir.clone(), dir.join("sub")])
                .into_iter()
                .map(|(p, _, _)| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        assert_eq!(names(MediaKind::Audio), ["a.mp3", "b.FLAC"]);
        assert_eq!(names(MediaKind::Video), ["c.mp4"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
