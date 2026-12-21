use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageFormat, ImageReader, Rgb, RgbImage};
use island_core::shelf::ImageAction;
use std::path::{Path, PathBuf};

pub(crate) fn export(path: &Path, action: ImageAction) -> Result<PathBuf> {
    ensure!(
        path.is_absolute() && path.is_file(),
        "Expected an image file"
    );
    let dir = path.parent().context("Missing folder")?;
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(192 * 1024 * 1024);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    use image::ImageDecoder;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let extension = match action {
        ImageAction::Jpeg => {
            let mut rgb = RgbImage::from_pixel(image.width(), image.height(), Rgb([255; 3]));
            for (dst, src) in rgb.pixels_mut().zip(image.into_rgba8().pixels()) {
                let alpha = src[3] as u16;
                for i in 0..3 {
                    dst[i] = (255 - (255 - src[i] as u16) * alpha / 255) as u8;
                }
            }
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 82).encode_image(&rgb)?;
            "jpg"
        }
        ImageAction::WebP => {
            image.write_to(&mut file, ImageFormat::WebP)?;
            "webp"
        }
        ImageAction::HalfSize => {
            image
                .thumbnail_exact((image.width() / 2).max(1), (image.height() / 2).max(1))
                .write_to(&mut file, ImageFormat::Png)?;
            "50.png"
        }
        ImageAction::Png => {
            image.write_to(&mut file, ImageFormat::Png)?;
            "png"
        }
    };
    let stem = path
        .file_stem()
        .context("Missing filename")?
        .to_string_lossy();
    for index in 1..=1000 {
        let dest = dir.join(format!("{stem}-Pillfer-{index}.{extension}"));
        match file.persist_noclobber(&dest) {
            Ok(_) => return Ok(dest),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => file = e.file,
            Err(e) => return Err(e.error.into()),
        }
    }
    anyhow::bail!("No free file name")
}

#[test]
fn exports_preserve_source_and_avoid_collisions() -> Result<()> {
    use image::GenericImageView;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("Ảnh.png");
    DynamicImage::new_rgba8(24, 16).save(&source)?;
    let original = std::fs::read(&source)?;
    let png = export(&source, ImageAction::Png)?;
    assert_ne!(png, export(&source, ImageAction::Png)?);
    let webp = export(&png, ImageAction::WebP)?;
    assert_eq!(image::open(&webp)?.get_pixel(0, 0)[3], 0);
    let jpeg = export(&webp, ImageAction::Jpeg)?;
    assert_eq!(image::open(&jpeg)?.get_pixel(0, 0).0, [255; 4]);
    let half = export(&jpeg, ImageAction::HalfSize)?;
    assert_eq!(image::open(half)?.dimensions(), (12, 8));
    assert_eq!(std::fs::read(&source)?, original);
    Ok(())
}
