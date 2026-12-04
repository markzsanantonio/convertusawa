# Convertusawa

A small Windows app, with a Sakura look, that:

1. **Converts images** between PNG, JPEG, WebP, BMP, TIFF, GIF and ICO. It accepts files or
   whole folders (drag and drop works too), keeps GIF/WebP/APNG animations, and rotates photos
   upright using their EXIF data.
2. **Downloads YouTube videos and playlists** as MP4, MKV or WebM, up to 4K, with optional
   subtitles, cover art and metadata. Each playlist is saved into its own folder named after the
   playlist (you can turn this off with *Playlists in their own folder*).
3. **Turns YouTube into audio**: MP3 at up to 320 kbps, or M4A, Opus, Vorbis, WAV or FLAC,
   with cover art and tags.
4. **Plays your music** in the app (Music Player): cover art, seek, shuffle, repeat and volume.
   Subfolders show up as folders you can open or play in one click. Music keeps playing while you
   use the other tools, and the home screen has a pause button.
5. **Lists your videos** (Video Player) with thumbnails, and opens them in your usual video
   player.

Music and videos are kept apart: the Music Player shows only audio files and the Video Player
only video files. Each starts with its YouTube page's save folder, and you can add more folders
with the folder button.

It is a Rust rewrite of *aPeach Converter*.

## Getting it

Download `Convertusawa.exe` from the
[latest release](https://github.com/markzsanantonio/convertusawa/releases/latest) and run it.
No install is needed. The app keeps its files in the folder it runs from:

| Folder / file   | What it holds                                       |
|-----------------|-----------------------------------------------------|
| `bin\`          | yt-dlp, Deno and FFmpeg, downloaded on first use     |
| `converted\`    | default output folders: `images`, `audio`, `video`  |
| `settings.json` | your last-used options                              |

## Staying up to date

YouTube changes often, and older downloaders then fail with errors like
`HTTP Error 403: Forbidden`. Convertusawa handles this in two ways:

- **Downloaders update themselves.** YouTube downloads go through the official
  [yt-dlp](https://github.com/yt-dlp/yt-dlp), with [Deno](https://deno.com) and FFmpeg.
  The app checks for newer versions every 12 hours, and you can update them any time from
  **Check Updates**. A YouTube change normally only needs a yt-dlp update, which the app
  installs by itself; you don't need a new Convertusawa.
- **The app updates itself.** The **Check Updates** button (top right of the home screen)
  compares your version with the latest GitHub Release. A dot on the button means an update
  is available. One click downloads the new exe, replaces the old one and restarts the app.
  This uses free GitHub Releases, so there is no server to host. The repository must be
  **public**.

## Publishing a new version

1. Change the code and bump `version` in `Cargo.toml` (for example `0.1.0` to `0.2.0`).
   AI agents working in this repo do this on their own (see [AGENTS.md](AGENTS.md)).
2. Push to `main`. The [release workflow](.github/workflows/release.yml) builds the exe and
   publishes it as release `v0.2.0`.
3. On any machine, click **Check Updates** and then **Update**.

## Building

You need Rust (stable, MSVC toolchain) on Windows.

```powershell
cargo build --release
Copy-Item target\release\Convertusawa.exe dist\Convertusawa.exe -Force
```

`cargo test` runs the unit tests. `cargo test live_download -- --ignored --nocapture` also
downloads a real video. See [AGENTS.md](AGENTS.md) for the project layout and conventions.

## Notes

- The converted image is turned upright using its EXIF orientation, but the EXIF data
  itself (camera, GPS, date) is not copied into it.
- Download only content you have the right to download.

## License

MIT - see [LICENSE](LICENSE).
