//! Where the app keeps its files. Everything lives next to the .exe - the
//! tools in `bin\`, the results in `converted\`, and `settings.json` - so the
//! app is portable: copy the folder (or just the .exe) and it works.

use std::path::{Path, PathBuf};

pub const SETTINGS_FILENAME: &str = "settings.json";

/// Next to the .exe in a release build, otherwise the crate root, so a debug
/// run never scatters files into `target\`.
pub fn app_dir() -> PathBuf {
    if cfg!(debug_assertions) {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    }

    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn settings_path() -> PathBuf {
    app_dir().join(SETTINGS_FILENAME)
}

/// yt-dlp.exe, deno.exe, ffmpeg.exe and ffprobe.exe.
pub fn bin_dir() -> PathBuf {
    app_dir().join("bin")
}

/// The default output folder for one page: `converted\images`, `\music`, `\video`.
pub fn converted_dir(kind: &str) -> PathBuf {
    app_dir().join("converted").join(kind)
}
