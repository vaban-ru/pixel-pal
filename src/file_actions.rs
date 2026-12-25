//! File drops use a native menu on the UI thread. Only the worker decodes images.
use crate::events::{AppEvent, EventBus};
use crate::i18n::{files as labels, Lang};
use image::codecs::{
    bmp::BmpDecoder,
    jpeg::{JpegDecoder, JpegEncoder},
    png::PngDecoder,
    webp::WebPDecoder,
};
use image::{DynamicImage, ImageDecoder, ImageFormat, Limits};
use std::fs::File;
use std::io::{BufReader, Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Action {
    Copy,
    Compress,
    Half,
    Fit(u32),
    Webp,
    Trash,
    Cancel,
}

pub fn use_menu(paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    if paths.len() == 1
        && paths[0]
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return false;
    }
    true
}

pub(crate) fn options(paths: &[PathBuf], trash: bool) -> Vec<Action> {
    let mut list = vec![Action::Copy];
    if paths.iter().all(|p| {
        matches!(
            ImageFormat::from_path(p),
            Ok(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp)
        )
    }) {
        list.extend([
            Action::Compress,
            Action::Webp,
            Action::Half,
            Action::Fit(800),
            Action::Fit(1280),
            Action::Fit(1920),
        ]);
    }
    if trash {
        list.push(Action::Trash);
    }
    list.push(Action::Cancel);
    list
}

pub struct DropMenu {
    pub paths: Vec<PathBuf>,
    pub lang: Lang,
    pub trash: bool,
    pub bus: EventBus,
}

impl DropMenu {
    pub(crate) fn execute(self, action: Action) {
        let Self {
            paths, lang, bus, ..
        } = self;
        match action {
            Action::Cancel => {}
            Action::Trash => bus.send(AppEvent::ConfirmTrash(paths)),
            Action::Copy => {
                let sep = if cfg!(windows) { "\r\n" } else { "\n" };
                let text = paths
                    .iter()
                    .map(|p| p.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(sep);
                let ok = crate::watcher::set_clipboard_text(&text).is_ok();
                bus.send(AppEvent::FileFeedback(labels::copied(lang, ok).into(), ok));
            }
            action => {
                // A large batch must not multiply peak memory by spawning parallel decoders.
                static BUSY: AtomicBool = AtomicBool::new(false);
                if BUSY.swap(true, Ordering::AcqRel) {
                    bus.send(AppEvent::FileFeedback(labels::busy(lang).into(), false));
                    return;
                }
                let sender = bus.clone();
                let worker = std::thread::Builder::new()
                    .name("image-export".into())
                    .spawn(move || {
                        let result =
                            std::panic::catch_unwind(|| export_batch(&paths, action, lang));
                        crate::win_monitor::trim_process_memory();
                        BUSY.store(false, Ordering::Release);
                        let (text, ok) =
                            result.unwrap_or_else(|_| (labels::error(lang).into(), false));
                        sender.send(AppEvent::FileFeedback(text, ok));
                    });
                if worker.is_err() {
                    BUSY.store(false, Ordering::Release);
                    bus.send(AppEvent::FileFeedback(labels::error(lang).into(), false));
                }
            }
        }
    }
}

fn export_batch(paths: &[PathBuf], action: Action, lang: Lang) -> (String, bool) {
    let mut saved = 0;
    let mut skipped = 0;
    let mut last = None;
    for path in paths {
        match export(path, action) {
            Ok(Some(output)) => {
                saved += 1;
                last = Some(output);
            }
            Ok(None) => skipped += 1,
            Err(_) => {}
        }
    }
    let errors = paths.len() - saved - skipped;
    let text = if paths.len() == 1 {
        if let Some(output) = last {
            labels::saved(
                lang,
                &output.file_name().unwrap_or_default().to_string_lossy(),
            )
        } else if skipped > 0 {
            labels::unchanged(lang, action == Action::Compress).into()
        } else {
            labels::error(lang).into()
        }
    } else {
        labels::summary(lang, saved, skipped, errors)
    };
    (text, errors == 0)
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn decode(mut decoder: impl ImageDecoder, limits: Limits) -> Result<DynamicImage> {
    decoder.set_limits(limits)?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > 32_000_000
        || decoder.total_bytes() > 160_000_000
    {
        return Err("unsupported image dimensions".into());
    }
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn export(path: &Path, action: Action) -> Result<Option<PathBuf>> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 100 * 1024 * 1024 {
        return Err("unsupported input".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(192 * 1024 * 1024);
    let source = ImageFormat::from_path(path)?;
    let reader = BufReader::new(file);
    let mut img = match source {
        ImageFormat::Png => {
            let png = PngDecoder::with_limits(reader, limits.clone())?;
            if png.is_apng()? {
                return Err("animation".into());
            }
            decode(png, limits)?
        }
        ImageFormat::WebP => {
            let webp = WebPDecoder::new(reader)?;
            if webp.has_animation() {
                return Err("animation".into());
            }
            decode(webp, limits)?
        }
        ImageFormat::Jpeg => decode(JpegDecoder::new(reader)?, limits)?,
        ImageFormat::Bmp => decode(BmpDecoder::new(reader)?, limits)?,
        _ => return Err("unsupported format".into()),
    };
    let (tag, format) = match action {
        Action::Webp => ("converted".to_string(), ImageFormat::WebP),
        Action::Compress => {
            let alpha = img.color().has_alpha()
                && image::GenericImageView::pixels(&img).any(|(_, _, p)| p[3] != 255);
            (
                "small".to_string(),
                if alpha {
                    ImageFormat::WebP
                } else {
                    ImageFormat::Jpeg
                },
            )
        }
        Action::Half | Action::Fit(_) => {
            let side = img.width().max(img.height());
            let limit = match action {
                Action::Fit(max) => max,
                _ => side.div_ceil(2),
            };
            if side <= limit {
                return Ok(None);
            }
            img = img.resize(limit, limit, image::imageops::FilterType::Lanczos3);
            (format!("{}x{}", img.width(), img.height()), source)
        }
        _ => return Err("invalid export".into()),
    };
    let mut bytes = Cursor::new(Vec::new());
    let ext = match format {
        ImageFormat::Jpeg => {
            let quality = if action == Action::Compress { 80 } else { 92 };
            JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(&img.into_rgb8())?;
            "jpg"
        }
        ImageFormat::WebP => {
            img.into_rgba8().write_to(&mut bytes, format)?;
            "webp"
        }
        ImageFormat::Bmp => {
            img.write_to(&mut bytes, format)?;
            "bmp"
        }
        _ => {
            img.write_to(&mut bytes, format)?;
            "png"
        }
    };
    let bytes = bytes.into_inner();
    if action == Action::Compress && bytes.len() as u64 >= meta.len() {
        return Ok(None);
    }
    Ok(Some(save_copy(path, &tag, ext, &bytes)?))
}

fn save_copy(path: &Path, tag: &str, ext: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    for n in 1..=999 {
        let mut name = path.file_stem().unwrap_or_default().to_owned();
        name.push(format!("-{tag}"));
        if n > 1 {
            name.push(format!(" ({n})"));
        }
        name.push(format!(".{ext}"));
        let dest = path.with_file_name(name);
        let mut file = match File::create_new(&dest) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        if let Err(e) = file.write_all(bytes).and_then(|_| file.flush()) {
            drop(file);
            let _ = std::fs::remove_file(&dest);
            return Err(e);
        }
        return Ok(dest);
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn menu_respects_skin_preview_and_recycle_setting() {
        assert!(!use_menu(&["skin.JSON".into()]));
        let photos = [
            "1.JPG".into(),
            "2.png".into(),
            "3.webp".into(),
            "4.bmp".into(),
        ];
        assert!(use_menu(&photos));
        assert!(options(&photos, false).contains(&Action::Webp));
        assert!(!options(&photos, false).contains(&Action::Trash));
        assert_eq!(
            options(&["a.png".into(), "b.pdf".into()], true),
            vec![Action::Copy, Action::Trash, Action::Cancel]
        );
        let old: crate::storage::AppSettings = serde_json::from_str("{}").unwrap();
        assert!(old.file_actions);
    }

    #[test]
    fn exports_are_independent_and_preserve_sources() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "pixel-pal-export-{}-{}",
            std::process::id(),
            crate::i18n::rand_u64()
        ));
        fs::create_dir(&dir)?;
        let src = dir.join("Тест 1.png");
        let img =
            image::RgbaImage::from_fn(160, 80, |x, y| image::Rgba([x as u8, y as u8, 42, 128]));
        img.save(&src)?;
        let original = fs::read(&src)?;
        let webp = export(&src, Action::Webp)?.unwrap();
        assert_eq!(image::open(&webp)?.into_rgba8(), img);
        let half = export(&webp, Action::Half)?.unwrap();
        assert_eq!(image::image_dimensions(&half)?, (80, 40));
        let existing = dir.join("Тест 1-80x40.png");
        fs::write(&existing, b"keep me")?;
        let copy = export(&src, Action::Half)?.unwrap();
        assert_eq!(copy, dir.join("Тест 1-80x40 (2).png"));
        assert_eq!(image::image_dimensions(&copy)?, (80, 40));
        assert_eq!(fs::read(&existing)?, b"keep me");
        assert!(export(&src, Action::Fit(800))?.is_none());
        let bmp = dir.join("photo.bmp");
        image::RgbImage::new(120, 240).save(&bmp)?;
        let compressed = export(&bmp, Action::Compress)?.unwrap();
        assert_eq!(compressed.extension().unwrap(), "jpg");
        assert!(fs::metadata(&compressed)?.len() < fs::metadata(&bmp)?.len());
        let fit = export(&compressed, Action::Fit(100))?.unwrap();
        assert_eq!(image::image_dimensions(fit)?, (50, 100));
        let bad = dir.join("corrupt.png");
        fs::write(&bad, b"not a png")?;
        let (msg, ok) = export_batch(&[bad, src.clone()], Action::Webp, Lang::En);
        assert!(!ok);
        assert_eq!(msg, labels::summary(Lang::En, 1, 0, 1));
        assert!(dir.join("Тест 1-converted (2).webp").exists());
        assert_eq!(fs::read(&src)?, original);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
