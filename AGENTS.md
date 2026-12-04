# AGENTS.md

Notes for AI agents (and people) working on Convertusawa, a Windows desktop app in
Rust (egui/eframe). It converts images, downloads YouTube videos and playlists, and
turns YouTube into audio. It is a port of the Python app "aPeach Converter".

## Rules

1. **Rebuild the exe after every change.** The owner tests from `dist\`:
   ```powershell
   cargo build --release
   Copy-Item target\release\Convertusawa.exe dist\Convertusawa.exe -Force
   ```
   If the copy fails, `dist\Convertusawa.exe` is still running. Ask the user to close it.
2. **Use only the Sakura theme.** The look comes from NucleusTool, trimmed to its Sakura skin
   (`src\theme\skins\sakura.rs`). Don't add theme pickers or other skins. Draw new
   visuals with the palette and token helpers in `src\theme\`, not with hard-coded colours.
3. **Before committing**, run `cargo test`, then `cargo clippy --release` (it must have no warnings),
   then `cargo fmt`.
4. **Bump the version yourself; don't wait to be asked.** Any change that alters the exe
   (code, `Cargo.toml` dependencies, assets) must also raise `version` in `Cargo.toml`, in the
   same commit. Follow semver while the version is `0.x`:
   - **Patch** (`0.1.0` → `0.1.1`): bug fixes and small tweaks.
   - **Minor** (`0.1.1` → `0.2.0`): new features or visible UI changes.
   - **Major** (`1.0.0`): only when the owner asks for it.

   If several changes go out in one push, bump only once, to the highest level needed. Don't bump
   for changes that leave the exe the same, such as docs (`*.md`), `.gitignore` or CI-only edits.
   After the bump, run `cargo build --release` so `Cargo.lock` picks up the new version.
   Mention the new version in the commit message, e.g. `Fix playlist parsing (v0.1.1)`.

   Why this matters: when a push to `main` carries a version without a matching
   `v<version>` tag, `.github/workflows/release.yml` builds it and publishes a GitHub Release.
   Every copy of the app then finds the update through *Check Updates*. A change pushed
   without a bump never reaches other machines.

## How it works

- **YouTube.** The app doesn't download from YouTube itself. It drives the official
  `yt-dlp.exe`, plus `deno.exe`, which yt-dlp needs to solve YouTube's JavaScript
  challenges, and FFmpeg, which merges and converts streams. All three are downloaded into
  `bin\` next to the exe on first use. yt-dlp and Deno are re-checked every 12 hours, or
  from the Updates screen. That is why YouTube changes (for example "HTTP Error 403") need
  a yt-dlp update, not a new build of this app.
- **Self-update.** `engine::selfupdate` reads the latest release of
  `markzsanantonio/convertusawa` from public GitHub Releases and downloads
  `Convertusawa.exe` to `.new`. It renames the running exe to `.old` (Windows allows this),
  moves the new one into place and restarts. The `.old` file is deleted on the next start.
  Self-update is disabled in debug builds.
- **Files.** Everything lives next to the exe: `bin\`, `converted\{images,music,video}`
  and `settings.json`. Debug builds use the crate root instead (these paths are gitignored).

## Layout

```
src\main.rs              window setup, icon, start-up cleanup
src\engine\              no UI code
  images.rs              image conversion (animated GIF/WebP/APNG, EXIF orientation)
  ytdlp.rs               yt-dlp arguments, playlist expansion, parallel downloads
  media.rs               player libraries: finding files, tags, thumbnails
  audio.rs               music playback (rodio; FFmpeg pipe for Opus/WebM)
  tools.rs               installing/updating yt-dlp, Deno, FFmpeg
  selfupdate.rs          Check Updates / install / restart
  net.rs, process.rs     HTTP downloads, child processes (cancel kills the tree)
  settings.rs, paths.rs  settings.json, app folders
src\ui\
  app.rs                 window: title bar, current screen, log console
  views\                 home, images, youtube (audio + video), music, videos, updates
                         (library.rs is shared by the players; their state lives in
                         views::Media, owned by the app, so music plays across screens)
  widgets.rs, chrome.rs, log_console.rs, text.rs, paint.rs
src\theme\               Sakura palette, tokens, canvas painter
assets\app_icon.ico      generated - see below
```

## Handy commands

```powershell
cargo test                                            # unit tests
cargo test live_download -- --ignored --nocapture     # real YouTube download (MP3 + MP4)
cargo test live_ffmpeg -- --ignored --nocapture       # real FFmpeg install
cargo test write_app_icon -- --ignored                # regenerate assets\app_icon.ico
cargo test contact_sheet -- --ignored                 # render the Sakura skin to %TEMP%
```

## Conventions

- Log lines start with a bracket tag that sets their colour (`[SUCCESS]`, `[ERROR]`,
  `[WARNING]`, `[SKIPPED]`, `[INFO]`, `[DOWNLOAD]`...). See `log_console::tag_for`.
- Long work runs on a `views::Job` thread and reports through `Progress` and the log
  sink. Dropping a job cancels it and ends its child processes.
- Files are written to `.part` first, then swapped in with `net::replace_file`.
