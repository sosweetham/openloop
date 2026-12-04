//! A library app's icon as the headset gets it: 128 × 128 straight-alpha RGBA8, the image
//! scaled to fit and centred on transparency (docs/ARCHITECTURE.md § App library).
//!
//! PNG is decoded here; anything else (JPEG, ICNS, ...) is first made a PNG by another program:
//! macOS's own `sips`, which reads every format ImageIO does, without linking ImageIO into
//! `openloopd`; on Linux `ffmpeg`, which reads JPEG, WebP, GIF, BMP, TIFF and SVG, and which
//! Linux hosts install for the media library too. Without it only PNG icons are shown.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicU64, Ordering};

use openloop_control::{Launch, RegisteredApp};

use crate::launch;

pub const ICON_SIZE: u16 = 128;
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Larger images are refused rather than decoded.
const MAX_SOURCE_PIXELS: u64 = 4096 * 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    pub size: u16,
    pub rgba: Vec<u8>,
}

/// The image `app`'s icon comes from: its own, else its bundle's `.icns`.
pub fn source(app: &RegisteredApp) -> Option<PathBuf> {
    if let Some(icon) = &app.icon {
        return Some(icon.clone());
    }
    let Launch::Bundle { path, .. } = &app.launch else {
        return None;
    };
    let resources = path.join("Contents/Resources");
    ["CFBundleIconFile", "CFBundleIconName"]
        .into_iter()
        .filter_map(|key| launch::bundle_value(path, key))
        .map(|name| {
            let file = resources.join(&name);
            if file.extension().is_some() {
                file
            } else {
                resources.join(format!("{name}.icns"))
            }
        })
        .find(|file| file.is_file())
}

/// The icon made from the image at `path`.
pub fn load(path: &Path) -> Result<Icon, String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let png = if bytes.starts_with(PNG_MAGIC) {
        bytes
    } else {
        convert(path)?
    };
    let (width, height, rgba) = decode_png(&png)?;
    Ok(Icon {
        size: ICON_SIZE,
        rgba: fit(width, height, &rgba, u32::from(ICON_SIZE)),
    })
}

/// The image at `path` as a PNG no larger than the icon.
#[cfg(not(target_os = "macos"))]
fn convert(path: &Path) -> Result<Vec<u8>, String> {
    let ffmpeg = ffmpeg().ok_or_else(|| {
        format!(
            "{} is not a PNG, and ffmpeg, which makes other images PNGs on Linux, is not \
             installed",
            path.display()
        )
    })?;
    let output = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf"])
        .arg(format!(
            "scale={ICON_SIZE}:{ICON_SIZE}:force_original_aspect_ratio=decrease"
        ))
        .args(["-c:v", "png", "-f", "image2pipe", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() && output.stdout.starts_with(PNG_MAGIC) => {
            Ok(output.stdout)
        }
        Ok(_) => Err(format!("ffmpeg cannot read {} as an image", path.display())),
        Err(e) => Err(format!("cannot run ffmpeg: {e}")),
    }
}

/// `ffmpeg` on `PATH`, else where distributions and Homebrew install it, since a systemd
/// user service's `PATH` is short.
#[cfg(not(target_os = "macos"))]
fn ffmpeg() -> Option<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .chain(
            [
                "/usr/local/bin",
                "/usr/bin",
                "/home/linuxbrew/.linuxbrew/bin",
            ]
            .map(PathBuf::from),
        )
        .map(|dir| dir.join("ffmpeg"))
        .find(|path| path.is_file())
}

/// The image at `path` as a PNG no larger than the icon.
#[cfg(target_os = "macos")]
fn convert(path: &Path) -> Result<Vec<u8>, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let out = std::env::temp_dir().join(format!(
        "openloopd-icon-{}-{}.png",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let ran = Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "--resampleHeightWidthMax"])
        .arg(ICON_SIZE.to_string())
        .arg(path)
        .arg("--out")
        .arg(&out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let png = fs::read(&out);
    let _ = fs::remove_file(&out);
    match (ran, png) {
        (Ok(status), Ok(png)) if status.success() => Ok(png),
        (Err(e), _) => Err(format!("cannot run sips: {e}")),
        _ => Err(format!("sips cannot read {} as an image", path.display())),
    }
}

/// Width, height and straight-alpha RGBA8 rows.
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("not a PNG: {e}"))?;
    let (width, height) = reader.info().size();
    if u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS {
        return Err(format!(
            "a {width} × {height} image is too large for an icon"
        ));
    }
    let mut buffer = vec![0; reader.output_buffer_size().ok_or("an image too large")?];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|e| format!("a broken PNG: {e}"))?;
    let pixels = &buffer[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        png::ColorType::Indexed => return Err("an indexed PNG was not expanded".into()),
    };
    Ok((frame.width, frame.height, rgba))
}

/// `size` × `size` RGBA8 holding the `width` × `height` image scaled to fit, keeping its
/// aspect, centred on transparency. Each output pixel averages the source pixels it covers,
/// weighted by their alpha so transparent pixels lend no colour to the edges.
pub fn fit(width: u32, height: u32, rgba: &[u8], size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
        return out;
    }
    let scale = (f64::from(size) / f64::from(width)).min(f64::from(size) / f64::from(height));
    let fitted = |n: u32| ((f64::from(n) * scale).round() as u32).clamp(1, size);
    let (fit_w, fit_h) = (fitted(width), fitted(height));
    let (left, top) = ((size - fit_w) / 2, (size - fit_h) / 2);
    let span = |i: u32, limit: u32| {
        let start = ((f64::from(i) / scale).floor() as u32).min(limit - 1);
        let end = ((f64::from(i + 1) / scale).ceil() as u32).clamp(start + 1, limit);
        start..end
    };
    for y in 0..fit_h {
        let rows = span(y, height);
        for x in 0..fit_w {
            let columns = span(x, width);
            let (mut sum, mut alpha, mut count) = ([0u64; 3], 0u64, 0u64);
            for sy in rows.clone() {
                for sx in columns.clone() {
                    let at = ((sy * width + sx) * 4) as usize;
                    let a = u64::from(rgba[at + 3]);
                    for c in 0..3 {
                        sum[c] += u64::from(rgba[at + c]) * a;
                    }
                    alpha += a;
                    count += 1;
                }
            }
            let at = (((top + y) * size + left + x) * 4) as usize;
            for c in 0..3 {
                out[at + c] = (sum[c] + alpha / 2).checked_div(alpha).unwrap_or(0) as u8;
            }
            out[at + 3] = ((alpha + count / 2) / count) as u8;
        }
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A `width` × `height` PNG, opaque red on its left half and transparent on its right.
    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let pixels: Vec<u8> = (0..height)
                .flat_map(|_| {
                    (0..width).flat_map(move |x| {
                        if x < width / 2 {
                            [255, 0, 0, 255]
                        } else {
                            [0, 0, 0, 0]
                        }
                    })
                })
                .collect();
            writer.write_image_data(&pixels).unwrap();
        }
        bytes
    }

    fn pixel(icon: &[u8], x: u32, y: u32) -> [u8; 4] {
        let at = ((y * u32::from(ICON_SIZE) + x) * 4) as usize;
        icon[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn a_wide_png_is_scaled_to_fit_and_letterboxed() {
        let dir = std::env::temp_dir().join(format!("olc-icon-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wide.png");
        fs::write(&path, png(512, 256)).unwrap();
        let icon = load(&path).unwrap();
        assert_eq!(icon.size, ICON_SIZE);
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);
        // 512 × 256 becomes 128 × 64, rows 32..96.
        assert_eq!(pixel(&icon.rgba, 10, 10), [0, 0, 0, 0], "letterbox");
        assert_eq!(pixel(&icon.rgba, 10, 64), [255, 0, 0, 255]);
        assert_eq!(pixel(&icon.rgba, 100, 64)[3], 0, "transparent half");
        assert_eq!(pixel(&icon.rgba, 10, 120), [0, 0, 0, 0], "letterbox");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_small_image_is_scaled_up() {
        let (w, h, rgba) = decode_png(&png(4, 4)).unwrap();
        let out = fit(w, h, &rgba, 128);
        assert_eq!(pixel(&out, 0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&out, 63, 127), [255, 0, 0, 255]);
        assert_eq!(pixel(&out, 64, 0)[3], 0);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn jpeg_and_webp_go_through_ffmpeg() {
        let dir = std::env::temp_dir().join(format!("olc-ffmpeg-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.png");
        fs::write(&source, png(256, 256)).unwrap();
        for format in ["jpg", "webp"] {
            let out = dir.join(format!("icon.{format}"));
            let made = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-y", "-i"])
                .arg(&source)
                .arg(&out)
                .status()
                .unwrap();
            assert!(made.success(), "ffmpeg made no {format}");
            let icon = load(&out).unwrap();
            let left = pixel(&icon.rgba, 10, 64);
            assert!(
                left[0] > 200 && left[1] < 60 && left[3] == 255,
                "{format}: {left:?}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn jpeg_and_icns_go_through_sips() {
        let dir = std::env::temp_dir().join(format!("olc-sips-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.png");
        fs::write(&source, png(256, 256)).unwrap();
        for format in ["jpeg", "icns"] {
            let out = dir.join(format!("icon.{format}"));
            let made = Command::new("/usr/bin/sips")
                .args(["-s", "format", format])
                .arg(&source)
                .arg("--out")
                .arg(&out)
                .stdout(Stdio::null())
                .status()
                .unwrap();
            assert!(made.success(), "sips made no {format}");
            let icon = load(&out).unwrap();
            let left = pixel(&icon.rgba, 10, 64);
            assert!(
                left[0] > 200 && left[1] < 60 && left[3] == 255,
                "{format}: {left:?}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_is_no_image_has_no_icon() {
        let dir = std::env::temp_dir().join(format!("olc-noicon-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.txt");
        fs::write(&path, "not an image").unwrap();
        assert!(load(&path).is_err());
        assert!(load(&dir.join("missing.png")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
