//! Application preview sizing and encoding, independent of native clipboard access.
use nooboard_clipboard::{Error, ImageData, Result};

pub(crate) fn thumbnail(image: &ImageData) -> Result<(Vec<u8>, u32, u32)> {
    use image::ImageEncoder;
    let (width, height, pixels) = image.rgba()?;
    let image = image::RgbaImage::from_raw(width, height, pixels).ok_or(Error::InvalidData)?;
    let preview = image::DynamicImage::ImageRgba8(image)
        .thumbnail(384, 256)
        .to_rgba8();
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(
            preview.as_raw(),
            preview.width(),
            preview.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| Error::InvalidData)?;
    Ok((bytes, width, height))
}
