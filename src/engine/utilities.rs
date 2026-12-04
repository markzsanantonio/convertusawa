//! Small things the engine modules share.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::log_lines::{LogSink, put};

/// Sends `text` as one line of the log.
pub fn put_line(log: &LogSink, text: impl AsRef<str>) {
    put(log, format!("{}\n", text.as_ref()));
}

/// A flag one thread sets and others can poll or wait on - the Cancel button.
#[derive(Debug, Default)]
pub struct Event {
    flag: Mutex<bool>,
    changed: Condvar,
}

impl Event {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&self) {
        *self.flag.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.changed.notify_all();
    }

    pub fn is_set(&self) -> bool {
        *self.flag.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until the flag is set or `timeout` passes. Returns the flag.
    pub fn wait(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut flag = self.flag.lock().unwrap_or_else(|e| e.into_inner());

        while !*flag {
            let now = Instant::now();

            if now >= deadline {
                break;
            }

            flag = self
                .changed
                .wait_timeout(flag, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }

        *flag
    }
}

/// What a running job shows under its buttons: how far along it is (None
/// for "busy, but no idea how far") and one line saying what it is doing.
#[derive(Clone, Debug, Default)]
pub struct ProgressInfo {
    pub fraction: Option<f32>,
    pub status: String,
}

/// Shared between a worker, which writes it, and the screen, which reads it
/// every frame.
#[derive(Clone, Debug, Default)]
pub struct Progress(Arc<Mutex<ProgressInfo>>);

impl Progress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&self, fraction: Option<f32>, status: impl Into<String>) {
        let mut info = self.0.lock().unwrap_or_else(|e| e.into_inner());
        info.fraction = fraction.map(|f| f.clamp(0.0, 1.0));
        info.status = status.into();
    }

    pub fn get(&self) -> ProgressInfo {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Opens a folder in Explorer, creating it first so the button always works.
pub fn open_folder(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

/// 1536 -> "1.5 KB".
pub fn human_size(bytes: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes.max(0.0);
    let mut unit = 0;

    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }

    if unit == 0 {
        format!("{value:.0} {}", units[unit])
    } else {
        format!("{value:.1} {}", units[unit])
    }
}

/// Seconds as "4.2s" or "3m 05s".
pub fn human_duration(secs: f64) -> String {
    if secs < 60.0 {
        return format!("{secs:.1}s");
    }

    let whole = secs.round() as u64;
    format!("{}m {:02}s", whole / 60, whole % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_durations_read_well() {
        assert_eq!(human_size(512.0), "512 B");
        assert_eq!(human_size(1536.0), "1.5 KB");
        assert_eq!(human_size(5.0 * 1024.0 * 1024.0), "5.0 MB");
        assert_eq!(human_duration(4.25), "4.2s");
        assert_eq!(human_duration(185.0), "3m 05s");
    }

    #[test]
    fn event_wait_times_out_and_sees_set() {
        let event = Event::new();
        assert!(!event.wait(Duration::from_millis(10)));
        event.set();
        assert!(event.wait(Duration::from_secs(5)));
    }
}
