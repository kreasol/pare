//! pare measures how compressing input images changes a model's results.
//!
//! Status: it can resize one image and encode it as JPEG.

use std::fmt;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageError};

/// The result of [`compress`].
#[derive(Debug)]
pub struct Compressed {
    /// The encoded JPEG file.
    pub jpeg: Vec<u8>,
    /// Width of the output image in pixels.
    pub width: u32,
    /// Height of the output image in pixels.
    pub height: u32,
}

/// Errors from [`compress`].
#[derive(Debug)]
pub enum Error {
    /// The target width is 0.
    ZeroWidth,
    /// The target width is larger than the original width.
    WidthTooLarge { width: u32, original: u32 },
    /// The JPEG quality is not in 1..=100.
    InvalidQuality(u8),
    /// The image library failed to encode the image.
    Image(ImageError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::ZeroWidth => write!(f, "width must be at least 1"),
            Error::WidthTooLarge { width, original } => write!(
                f,
                "width {width} is larger than the original width {original}"
            ),
            Error::InvalidQuality(quality) => {
                write!(f, "quality {quality} is not in 1..=100")
            }
            Error::Image(err) => write!(f, "image error: {err}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Image(err) => Some(err),
            _ => None,
        }
    }
}

/// Resizes `img` to `width` pixels and encodes it as JPEG with `quality`.
///
/// The height keeps the aspect ratio. It is rounded to the nearest pixel
/// and is at least 1. The resize uses the `Triangle` filter (bilinear).
///
/// The width must be between 1 and the original width: pare only reduces
/// data, so it does not upscale. The quality must be in 1..=100.
///
/// Known limits:
/// - Alpha is dropped without blending. Transparent pixels keep their color.
/// - EXIF orientation is not applied. A rotated photo stays rotated.
pub fn compress(img: &DynamicImage, width: u32, quality: u8) -> Result<Compressed, Error> {
    let original_width = img.width();
    if width == 0 {
        return Err(Error::ZeroWidth);
    }
    if width > original_width {
        return Err(Error::WidthTooLarge {
            width,
            original: original_width,
        });
    }
    if !(1..=100).contains(&quality) {
        return Err(Error::InvalidQuality(quality));
    }

    // u64 so that height * width cannot overflow.
    let w = u64::from(original_width);
    let h = u64::from(img.height());
    let rounded = (h * u64::from(width) + w / 2) / w;
    // Never larger than the original height, because width <= original width.
    let height = rounded.max(1) as u32;

    let rgb = img
        .resize_exact(width, height, FilterType::Triangle)
        .to_rgb8();

    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, quality)
        .encode_image(&rgb)
        .map_err(Error::Image)?;

    Ok(Compressed {
        jpeg,
        width,
        height,
    })
}
