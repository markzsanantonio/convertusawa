//! Plays one audio file at a time through the default output device.
//! MP3, M4A/AAC, FLAC, WAV and Ogg Vorbis are decoded in-process; anything
//! else (Opus, WebM audio) is decoded by FFmpeg into a pipe.

use std::fs::File;
use std::io::{BufReader, Read};
use std::num::NonZero;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Decoder, MixerDeviceSink, Player, SampleRate, Source};

use super::process::CREATE_NO_WINDOW;
use super::tools;

/// Extensions the in-process decoders handle; the rest go through FFmpeg.
const NATIVE: [&str; 7] = ["mp3", "m4a", "aac", "flac", "wav", "ogg", "oga"];

pub struct AudioOut {
    /// Opened on the first play, so a machine with no sound device only fails
    /// when asked to play.
    device: Option<MixerDeviceSink>,
    player: Option<Player>,
    volume: f32,
    loaded: bool,
}

impl Default for AudioOut {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioOut {
    pub fn new() -> Self {
        AudioOut {
            device: None,
            player: None,
            volume: 0.8,
            loaded: false,
        }
    }

    fn player(&mut self) -> Result<&Player, String> {
        if self.player.is_none() {
            let mut device = rodio::DeviceSinkBuilder::open_default_sink()
                .map_err(|e| format!("No sound output available: {e}"))?;
            device.log_on_drop(false);
            let player = Player::connect_new(device.mixer());
            player.set_volume(perceived(self.volume));
            self.device = Some(device);
            self.player = Some(player);
        }
        Ok(self.player.as_ref().unwrap())
    }

    /// Replaces whatever is playing with `path`, from the start, playing.
    pub fn load(&mut self, path: &Path, duration: Option<Duration>) -> Result<(), String> {
        self.loaded = false;
        let source = open(path, duration)?;
        let player = self.player()?;
        player.clear();
        player.append(source);
        player.play();
        self.loaded = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(p) = &self.player {
            p.clear();
        }
        self.loaded = false;
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn is_paused(&self) -> bool {
        self.player.as_ref().is_none_or(|p| p.is_paused())
    }

    pub fn set_paused(&self, paused: bool) {
        if let Some(p) = &self.player {
            if paused { p.pause() } else { p.play() }
        }
    }

    /// True once a loaded track has played to its end.
    pub fn finished(&self) -> bool {
        self.loaded && self.player.as_ref().is_some_and(|p| p.empty())
    }

    pub fn position(&self) -> Duration {
        self.player.as_ref().map_or(Duration::ZERO, |p| p.get_pos())
    }

    pub fn seek(&self, to: Duration) -> Result<(), String> {
        match &self.player {
            Some(p) if self.loaded => p.try_seek(to).map_err(|e| e.to_string()),
            _ => Ok(()),
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// 0.0 to 1.0, as the slider shows it.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(p) = &self.player {
            p.set_volume(perceived(self.volume));
        }
    }
}

/// Loudness grows roughly with the cube of the amplitude, so a linear slider
/// would do all its work in the first quarter.
fn perceived(v: f32) -> f32 {
    v * v * v
}

type Boxed = Box<dyn Source<Item = rodio::Sample> + Send>;

fn open(path: &Path, duration: Option<Duration>) -> Result<Boxed, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if NATIVE.contains(&ext.as_str()) {
        let file = File::open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let decoded = Decoder::builder()
            .with_data(BufReader::new(file))
            .with_byte_len(len)
            .with_seekable(true)
            .with_hint(&ext)
            .build();
        if let Ok(decoder) = decoded {
            return Ok(Box::new(decoder));
        }
    }

    // Not a format decoded in-process, or a file the decoder refused.
    let ffmpeg = tools::find_ffmpeg()
        .map(|dir| dir.join("ffmpeg.exe"))
        .ok_or_else(|| {
            format!("Playing .{ext} files needs FFmpeg - install it from Check Updates.")
        })?;
    Ok(Box::new(FfmpegSource::new(
        ffmpeg,
        path.to_path_buf(),
        duration,
        Duration::ZERO,
    )?))
}

const PIPE_RATE: u32 = 48_000;
const PIPE_CHANNELS: u16 = 2;

/// Float samples from `ffmpeg -f f32le`. Seeking restarts FFmpeg at the new
/// position.
struct FfmpegSource {
    ffmpeg: PathBuf,
    path: PathBuf,
    duration: Option<Duration>,
    child: Child,
    out: BufReader<ChildStdout>,
    /// Samples handed out, to keep left and right in step across a seek.
    emitted: u64,
    pad: bool,
}

impl FfmpegSource {
    fn new(
        ffmpeg: PathBuf,
        path: PathBuf,
        duration: Option<Duration>,
        start: Duration,
    ) -> Result<Self, String> {
        let (child, out) = spawn(&ffmpeg, &path, start)?;
        Ok(FfmpegSource {
            ffmpeg,
            path,
            duration,
            child,
            out,
            emitted: 0,
            pad: false,
        })
    }
}

fn spawn(
    ffmpeg: &Path,
    path: &Path,
    start: Duration,
) -> Result<(Child, BufReader<ChildStdout>), String> {
    let mut child = Command::new(ffmpeg)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-ss",
            &format!("{:.3}", start.as_secs_f64()),
            "-i",
        ])
        .arg(path)
        .args([
            "-vn",
            "-f",
            "f32le",
            "-ac",
            &PIPE_CHANNELS.to_string(),
            "-ar",
            &PIPE_RATE.to_string(),
            "-",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot start FFmpeg: {e}"))?;
    let out = BufReader::with_capacity(64 * 1024, child.stdout.take().unwrap());
    Ok((child, out))
}

impl Drop for FfmpegSource {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Iterator for FfmpegSource {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        self.emitted += 1;
        if self.pad {
            self.pad = false;
            return Some(0.0);
        }
        let mut b = [0u8; 4];
        self.out.read_exact(&mut b).ok()?;
        Some(f32::from_le_bytes(b) as rodio::Sample)
    }
}

impl Source for FfmpegSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        NonZero::new(PIPE_CHANNELS).unwrap()
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(PIPE_RATE).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let (child, out) = spawn(&self.ffmpeg, &self.path, pos)
            .map_err(|e| SeekError::Other(std::sync::Arc::new(std::io::Error::other(e))))?;
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.child = child;
        self.out = out;
        // A seek mid-frame would start the new stream's left sample in the
        // right channel; one silent sample finishes the frame first.
        self.pad = !self.emitted.is_multiple_of(PIPE_CHANNELS as u64);
        Ok(())
    }
}
