//! Image conversion: files and folders in, one format out. Decoding goes
//! through the `image` crate (with EXIF orientation applied); encoding uses
//! the best encoder at hand for each format - libwebp for lossy WebP, LZW
//! for TIFF - and keeps animation when both ends support it (GIF, WebP, PNG).

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngDecoder, PngEncoder};
use image::codecs::webp::WebPDecoder;
use image::{
    AnimationDecoder, Delay, DynamicImage, Frame, ImageDecoder, ImageError, ImageFormat,
    ImageReader,
};

use super::log_lines::LogSink;
use super::net;
use super::utilities::{Event, Progress, human_duration, put_line};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Png,
    Jpeg,
    Webp,
    Bmp,
    Tiff,
    Gif,
    Ico,
}

impl Target {
    pub const ALL: [Target; 7] = [
        Self::Png,
        Self::Jpeg,
        Self::Webp,
        Self::Bmp,
        Self::Tiff,
        Self::Gif,
        Self::Ico,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Webp => "WEBP",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Gif => "GIF",
            Self::Ico => "ICO",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Gif => "gif",
            Self::Ico => "ico",
        }
    }

    /// Whether the quality slider means anything for this format.
    pub fn uses_quality(self) -> bool {
        matches!(self, Self::Jpeg | Self::Webp)
    }

    fn animates(self) -> bool {
        matches!(self, Self::Gif | Self::Webp | Self::Png)
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| t.label().eq_ignore_ascii_case(label))
    }
}

pub const DEFAULT_QUALITY: u8 = 90;

/// File extensions picked up when scanning folders.
pub const READABLE: [&str; 22] = [
    "png", "jpg", "jpeg", "jpe", "jfif", "webp", "bmp", "dib", "tif", "tiff", "gif", "ico", "tga",
    "pnm", "pbm", "pgm", "ppm", "pam", "qoi", "hdr", "apng", "avif",
];

/// The largest icon Windows uses; bigger images are scaled down for ICO.
const ICO_MAX: u32 = 256;
/// Animations with more frames than this are refused rather than risk
/// running out of memory.
const MAX_FRAMES: usize = 5000;
const MAX_ANIMATION_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Options {
    pub target: Target,
    /// 1-100, for JPEG and WebP.
    pub quality: u8,
    pub recursive: bool,
    pub overwrite: bool,
    pub delete_originals: bool,
    pub out_dir: PathBuf,
}

pub fn is_readable(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| READABLE.contains(&e.to_ascii_lowercase().as_str()))
}

/// A file to convert, and the subfolder of the output it goes in.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub path: PathBuf,
    pub rel_dir: PathBuf,
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn walk(root: &Path, dir: &Path, recursive: bool, skip: &Path, out: &mut Vec<Source>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort_by_key(|p| p.to_string_lossy().to_lowercase());

    for path in entries {
        if path.is_dir() {
            if recursive && !same_path(&path, skip) {
                walk(root, &path, recursive, skip, out);
            }
        } else if is_readable(&path) {
            let rel_dir = path
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(Path::to_path_buf)
                .unwrap_or_default();
            out.push(Source { path, rel_dir });
        }
    }
}

/// The images in the picked files and folders. A folder's subfolders are
/// kept in the output when `recursive`; the output folder itself is never read.
pub fn scan(inputs: &[PathBuf], recursive: bool, out_dir: &Path) -> Vec<Source> {
    let mut found = Vec::new();

    for input in inputs {
        if input.is_dir() {
            walk(input, input, recursive, out_dir, &mut found);
        } else if input.is_file() {
            found.push(Source {
                path: input.clone(),
                rel_dir: PathBuf::new(),
            });
        }
    }

    let mut seen = std::collections::HashSet::new();
    found.retain(|s| seen.insert(s.path.clone()));
    found
}

#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub src: PathBuf,
    pub dest: PathBuf,
}

/// Where each source is written. Two sources wanting the same name (a.png
/// and a.jpg to WebP) get "a (1).webp"; so does an existing file unless
/// overwriting is on. A file already in the target format and place keeps
/// its own name, and is skipped when converting.
pub fn plan(sources: &[Source], target: Target, out_dir: &Path, overwrite: bool) -> Vec<Planned> {
    let mut claimed = std::collections::HashSet::new();
    let mut planned = Vec::with_capacity(sources.len());

    for source in sources {
        let dir = out_dir.join(&source.rel_dir);
        let stem = source
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".to_owned());
        let mut n = 0;

        let dest = loop {
            let name = if n == 0 {
                format!("{stem}.{}", target.ext())
            } else {
                format!("{stem} ({n}).{}", target.ext())
            };
            let dest = dir.join(&name);
            let key = dest.to_string_lossy().to_lowercase();
            let is_self = same_path(&dest, &source.path);
            let taken = claimed.contains(&key) || (!overwrite && !is_self && dest.exists());

            if !taken {
                claimed.insert(key);
                break dest;
            }
            n += 1;
        };

        planned.push(Planned {
            src: source.path.clone(),
            dest,
        });
    }

    planned
}

#[derive(Debug)]
enum Failure {
    Skipped(String),
    Failed(String),
}

impl From<ImageError> for Failure {
    fn from(e: ImageError) -> Self {
        match e {
            ImageError::Unsupported(_) => Failure::Skipped("not a recognised image".to_owned()),
            ImageError::Limits(_) => {
                Failure::Failed("image is suspiciously large, refused".to_owned())
            }
            ImageError::IoError(e) => io_failure(e),
            e => Failure::Failed(e.to_string()),
        }
    }
}

fn io_failure(e: std::io::Error) -> Failure {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        Failure::Failed("permission denied (file in use?)".to_owned())
    } else {
        Failure::Failed(e.to_string())
    }
}

/// A decoded picture: one image, or every frame of an animation.
enum Picture {
    Still(DynamicImage),
    Animated(Vec<Frame>),
}

fn reader(path: &Path) -> Result<BufReader<File>, Failure> {
    File::open(path).map(BufReader::new).map_err(io_failure)
}

fn collect_frames(frames: image::Frames) -> Result<Vec<Frame>, Failure> {
    let mut out = Vec::new();
    let mut bytes = 0u64;

    for frame in frames {
        let frame = frame?;
        bytes += frame.buffer().as_raw().len() as u64;

        if out.len() >= MAX_FRAMES || bytes > MAX_ANIMATION_BYTES {
            return Err(Failure::Failed(
                "animation is too long to convert".to_owned(),
            ));
        }
        out.push(frame);
    }

    Ok(out)
}

/// Whether a GIF / WebP / PNG has more than one frame. Some(frames) only
/// when `keep` asks for them; otherwise just the answer.
fn animation(
    path: &Path,
    format: ImageFormat,
    keep: bool,
) -> Result<(bool, Option<Vec<Frame>>), Failure> {
    let frames = match format {
        ImageFormat::Gif => GifDecoder::new(reader(path)?)?.into_frames(),
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(reader(path)?)?;
            if !decoder.has_animation() {
                return Ok((false, None));
            }
            decoder.into_frames()
        }
        ImageFormat::Png => {
            let decoder = PngDecoder::new(reader(path)?)?;
            if !decoder.is_apng()? {
                return Ok((false, None));
            }
            decoder.apng()?.into_frames()
        }
        _ => return Ok((false, None)),
    };

    if !keep {
        return Ok((frames.take(2).count() > 1, None));
    }

    let frames = collect_frames(frames)?;
    Ok((frames.len() > 1, Some(frames)))
}

fn decode(path: &Path, target: Target, notes: &mut Vec<&'static str>) -> Result<Picture, Failure> {
    let format = ImageReader::open(path)
        .map_err(io_failure)?
        .with_guessed_format()
        .map_err(io_failure)?
        .format()
        .ok_or_else(|| Failure::Skipped("not a recognised image".to_owned()))?;

    // A broken animation still converts as a still, from its first frame.
    if let Ok((true, frames)) = animation(path, format, target.animates()) {
        match frames {
            Some(frames) => return Ok(Picture::Animated(frames)),
            None => notes.push("first frame only"),
        }
    }

    let mut decoder = ImageReader::open(path)
        .map_err(io_failure)?
        .with_guessed_format()
        .map_err(io_failure)?
        .into_decoder()?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder)?;

    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }

    Ok(Picture::Still(image))
}

/// JPEG and BMP cannot hold transparency: see-through parts become white.
fn flatten_on_white(image: &DynamicImage) -> DynamicImage {
    if !image.color().has_alpha() {
        return DynamicImage::ImageRgb8(image.to_rgb8());
    }

    let rgba = image.to_rgba8();
    let rgb = image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let a = a as u32;
        let mix = |c: u8| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    });
    DynamicImage::ImageRgb8(rgb)
}

/// Milliseconds a frame shows for.
fn delay_ms(delay: Delay) -> u32 {
    let (num, den) = delay.numer_denom_ms();
    if den == 0 {
        100
    } else {
        (num as f64 / den as f64).round() as u32
    }
}

fn encode_still(
    image: &DynamicImage,
    target: Target,
    quality: u8,
    out: &mut BufWriter<File>,
) -> Result<(), Failure> {
    match target {
        Target::Png => image.write_with_encoder(PngEncoder::new_with_quality(
            out,
            CompressionType::Best,
            FilterType::Adaptive,
        ))?,
        Target::Jpeg => flatten_on_white(image)
            .write_with_encoder(JpegEncoder::new_with_quality(out, quality))?,
        Target::Bmp => flatten_on_white(image).write_to(out, ImageFormat::Bmp)?,
        Target::Ico => {
            let fitted = if image.width() > ICO_MAX || image.height() > ICO_MAX {
                image.resize(ICO_MAX, ICO_MAX, image::imageops::FilterType::Lanczos3)
            } else {
                image.clone()
            };
            DynamicImage::ImageRgba8(fitted.to_rgba8()).write_to(out, ImageFormat::Ico)?;
        }
        Target::Gif => encode_gif(vec![Frame::new(image.to_rgba8())], out)?,
        Target::Tiff => {
            use tiff::encoder::{Compression, Predictor, TiffEncoder, colortype};
            let fail = |e: tiff::TiffError| Failure::Failed(format!("TIFF encoding failed: {e}"));
            let mut encoder = TiffEncoder::new(out)
                .map_err(fail)?
                .with_compression(Compression::Lzw)
                .with_predictor(Predictor::Horizontal);
            let (w, h) = (image.width(), image.height());

            if image.color().has_alpha() {
                encoder
                    .write_image::<colortype::RGBA8>(w, h, image.to_rgba8().as_raw())
                    .map_err(fail)?;
            } else {
                encoder
                    .write_image::<colortype::RGB8>(w, h, image.to_rgb8().as_raw())
                    .map_err(fail)?;
            }
        }
        Target::Webp => {
            let (w, h) = (image.width(), image.height());
            let memory = if image.color().has_alpha() {
                let rgba = image.to_rgba8();
                webp::Encoder::from_rgba(rgba.as_raw(), w, h).encode(quality as f32)
            } else {
                let rgb = image.to_rgb8();
                webp::Encoder::from_rgb(rgb.as_raw(), w, h).encode(quality as f32)
            };
            out.write_all(&memory).map_err(io_failure)?;
        }
    }

    Ok(())
}

fn encode_gif(frames: Vec<Frame>, out: &mut BufWriter<File>) -> Result<(), Failure> {
    let mut encoder = GifEncoder::new_with_speed(out, 10);
    encoder.set_repeat(Repeat::Infinite)?;
    encoder.encode_frames(frames)?;
    Ok(())
}

fn encode_animation(
    frames: Vec<Frame>,
    target: Target,
    quality: u8,
    out: &mut BufWriter<File>,
) -> Result<(), Failure> {
    let (w, h) = frames
        .first()
        .map(|f| f.buffer().dimensions())
        .unwrap_or((1, 1));

    match target {
        Target::Gif => encode_gif(frames, out),
        Target::Webp => {
            let mut config = webp::WebPConfig::new()
                .map_err(|_| Failure::Failed("WebP encoder failed to start".to_owned()))?;
            config.quality = quality as f32;
            config.lossless = 0;
            let mut encoder = webp::AnimEncoder::new(w, h, &config);
            encoder.set_loop_count(0);
            let mut timestamp = 0i32;

            for frame in &frames {
                encoder.add_frame(webp::AnimFrame::from_rgba(
                    frame.buffer().as_raw(),
                    w,
                    h,
                    timestamp,
                ));
                timestamp = timestamp.saturating_add(delay_ms(frame.delay()) as i32);
            }

            let memory = encoder
                .try_encode()
                .map_err(|e| Failure::Failed(format!("WebP encoding failed: {e:?}")))?;
            out.write_all(&memory).map_err(io_failure)
        }
        Target::Png => {
            let fail = |e: png::EncodingError| Failure::Failed(format!("PNG encoding failed: {e}"));
            let mut encoder = png::Encoder::new(out, w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::High);
            encoder.set_animated(frames.len() as u32, 0).map_err(fail)?;
            let mut writer = encoder.write_header().map_err(fail)?;

            for frame in &frames {
                writer
                    .set_frame_delay(delay_ms(frame.delay()).min(u16::MAX as u32) as u16, 1000)
                    .map_err(fail)?;
                writer
                    .write_image_data(frame.buffer().as_raw())
                    .map_err(fail)?;
            }
            writer.finish().map_err(fail)
        }
        _ => unreachable!("only GIF, WebP and PNG animate"),
    }
}

/// Converts one file. Ok carries any notes for the log line.
fn convert_one(job: &Planned, opts: &Options) -> Result<Vec<&'static str>, Failure> {
    if same_path(&job.src, &job.dest) {
        return Err(Failure::Skipped(
            "already in target format at this location".to_owned(),
        ));
    }

    let mut notes = Vec::new();
    let picture = decode(&job.src, opts.target, &mut notes)?;

    if let Some(dir) = job.dest.parent() {
        std::fs::create_dir_all(dir).map_err(io_failure)?;
    }

    let part = net::part_path(&job.dest);
    let written = (|| {
        let mut out = BufWriter::new(File::create(&part).map_err(io_failure)?);

        match picture {
            Picture::Still(image) => encode_still(&image, opts.target, opts.quality, &mut out)?,
            Picture::Animated(frames) => {
                encode_animation(frames, opts.target, opts.quality, &mut out)?
            }
        }

        out.flush().map_err(io_failure)
    })();

    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }

    if let Err(e) = net::replace_file(&part, &job.dest) {
        let _ = std::fs::remove_file(&part);
        return Err(Failure::Failed(e));
    }

    if opts.delete_originals {
        match std::fs::remove_file(&job.src) {
            Ok(()) => notes.push("original deleted"),
            Err(_) => notes.push("original could not be deleted"),
        }
    }

    Ok(notes)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    pub converted: usize,
    pub skipped: usize,
    pub failed: usize,
    pub cancelled: bool,
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Converts everything in `inputs`, several files at once.
pub fn run(
    inputs: &[PathBuf],
    opts: &Options,
    log: &LogSink,
    cancel: &Event,
    progress: &Progress,
) -> Summary {
    let started = Instant::now();
    progress.set(None, "Looking for images...");
    let sources = scan(inputs, opts.recursive, &opts.out_dir);

    if sources.is_empty() {
        put_line(log, "[WARNING] No images found in what was picked.");
        progress.set(Some(1.0), "Nothing to convert");
        return Summary::default();
    }

    let jobs = plan(&sources, opts.target, &opts.out_dir, opts.overwrite);
    let total = jobs.len();
    let workers = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8)
        .min(total);
    put_line(
        log,
        format!("[CONVERT] {total} image(s) to {}...", opts.target.label()),
    );

    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let counts = Mutex::new(Summary::default());

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::SeqCst);

                    if index >= total || cancel.is_set() {
                        break;
                    }

                    let job = &jobs[index];
                    let name = display_name(&job.src);
                    let result = convert_one(job, opts);
                    let mut counts = counts.lock().unwrap();

                    match result {
                        Ok(notes) => {
                            counts.converted += 1;
                            let notes = if notes.is_empty() {
                                String::new()
                            } else {
                                format!(" ({})", notes.join(", "))
                            };
                            put_line(
                                log,
                                format!("[SUCCESS] {name} -> {}{notes}", display_name(&job.dest)),
                            );
                        }
                        Err(Failure::Skipped(why)) => {
                            counts.skipped += 1;
                            put_line(log, format!("[SKIPPED] {name}: {why}"));
                        }
                        Err(Failure::Failed(why)) => {
                            counts.failed += 1;
                            put_line(log, format!("[ERROR] {name}: {why}"));
                        }
                    }
                    drop(counts);

                    let done = finished.fetch_add(1, Ordering::SeqCst) + 1;
                    progress.set(
                        Some(done as f32 / total as f32),
                        format!("Converted {done} of {total}"),
                    );
                }
            });
        }
    });

    let mut summary = counts.into_inner().unwrap();
    summary.cancelled = cancel.is_set();
    let took = human_duration(started.elapsed().as_secs_f64());
    let head = if summary.cancelled {
        "--- Cancelled"
    } else {
        "--- Finished"
    };
    put_line(
        log,
        format!(
            "{head}: {} converted, {} skipped, {} failed in {took} ---",
            summary.converted, summary.skipped, summary.failed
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

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("convertusawa-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn source(path: PathBuf) -> Source {
        Source {
            path,
            rel_dir: PathBuf::new(),
        }
    }

    #[test]
    fn plan_resolves_name_clashes() {
        let dir = temp_dir("plan");
        std::fs::write(dir.join("b.webp"), b"x").unwrap();
        let sources = [
            source(dir.join("a.png")),
            source(dir.join("a.jpg")),
            source(dir.join("b.png")),
        ];

        let names = |overwrite| -> Vec<String> {
            plan(&sources, Target::Webp, &dir, overwrite)
                .iter()
                .map(|p| display_name(&p.dest))
                .collect()
        };

        assert_eq!(names(false), ["a.webp", "a (1).webp", "b (1).webp"]);
        assert_eq!(names(true), ["a.webp", "a (1).webp", "b.webp"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn converts_and_keeps_animation() {
        let dir = temp_dir("convert");
        let src = dir.join("anim.gif");
        let frames: Vec<Frame> = (0..3u8)
            .map(|i| {
                Frame::from_parts(
                    image::RgbaImage::from_pixel(8, 8, image::Rgba([i * 80, 0, 0, 255])),
                    0,
                    0,
                    Delay::from_numer_denom_ms(100, 1),
                )
            })
            .collect();
        encode_gif(frames, &mut BufWriter::new(File::create(&src).unwrap())).unwrap();

        for target in Target::ALL {
            let opts = Options {
                target,
                quality: DEFAULT_QUALITY,
                recursive: false,
                overwrite: true,
                delete_originals: false,
                out_dir: dir.join("out"),
            };
            let job = Planned {
                src: src.clone(),
                dest: dir.join("out").join(format!("anim.{}", target.ext())),
            };
            let notes =
                convert_one(&job, &opts).unwrap_or_else(|_| panic!("{} failed", target.label()));
            assert!(job.dest.is_file());
            assert_eq!(
                notes.contains(&"first frame only"),
                !target.animates(),
                "{}",
                target.label()
            );

            if target != Target::Gif {
                let format = ImageFormat::from_extension(target.ext()).unwrap();
                let (animated, _) = animation(&job.dest, format, false).unwrap_or((false, None));
                assert_eq!(animated, target.animates(), "{} animation", target.label());
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transparency_flattens_to_white() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([0, 0, 0, 0]),
        ));
        assert_eq!(
            flatten_on_white(&image).to_rgb8().get_pixel(0, 0).0,
            [255, 255, 255]
        );
    }
}
