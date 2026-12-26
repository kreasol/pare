//! pare measures how compressing input images changes a model's results.
//!
//! Status: it can resize one image and encode it as JPEG, or sweep a
//! folder of images over many widths and qualities.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageError};

pub mod detect;
pub mod external;
pub mod tune;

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
    /// A list of widths or qualities for [`sweep`] is empty.
    EmptyList,
    /// The folder for [`sweep`] could not be read.
    Io(io::Error),
    /// The model input or output does not have the expected shape.
    ModelOutput(String),
    /// An external detector failed: it could not start, sent a bad
    /// reply, timed out or exited. The text says what happened.
    External(String),
    /// Detecting twice on the same image gave different results.
    NotDeterministic(String),
    /// ONNX Runtime failed. Needs the `detect` feature.
    #[cfg(feature = "detect")]
    Ort(ort::Error),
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
            Error::EmptyList => write!(f, "widths and qualities must not be empty"),
            Error::Io(err) => write!(f, "{err}"),
            Error::ModelOutput(message) => write!(f, "unexpected model: {message}"),
            Error::External(message) => write!(f, "{message}"),
            Error::NotDeterministic(message) => {
                write!(f, "detection is not deterministic: {message}")
            }
            #[cfg(feature = "detect")]
            Error::Ort(err) => write!(f, "ONNX Runtime error: {err}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Image(err) => Some(err),
            Error::Io(err) => Some(err),
            #[cfg(feature = "detect")]
            Error::Ort(err) => Some(err),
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

/// The header line of the CSV that [`SweepRow::to_csv`] writes.
pub const CSV_HEADER: &str = "file,original_width,original_height,original_bytes,width,height,quality,output_bytes,encode_ms";

/// One result of [`sweep`]: one file at one width and one quality.
#[derive(Debug)]
pub struct SweepRow {
    /// File name, without the folder.
    pub file: String,
    pub original_width: u32,
    pub original_height: u32,
    /// Size of the input file in bytes.
    pub original_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub quality: u8,
    /// Size of the JPEG in bytes.
    pub output_bytes: usize,
    /// Time of [`compress`] (resize + encode) in milliseconds.
    /// Reading and decoding the file is not included.
    pub encode_ms: f64,
}

impl SweepRow {
    /// One CSV line in the column order of [`CSV_HEADER`], without a newline.
    pub fn to_csv(&self) -> String {
        format!(
            "{},{},{},{},{},{},{},{},{:.3}",
            csv_field(&self.file),
            self.original_width,
            self.original_height,
            self.original_bytes,
            self.width,
            self.height,
            self.quality,
            self.output_bytes,
            self.encode_ms
        )
    }
}

/// A file, or a file at one width, that [`sweep`] did not process.
#[derive(Debug)]
pub struct Skip {
    pub file: String,
    pub reason: String,
}

/// The result of [`sweep`].
#[derive(Debug)]
pub struct Sweep {
    pub rows: Vec<SweepRow>,
    pub skipped: Vec<Skip>,
}

/// Runs [`compress`] on every file in `folder` for every width and quality.
///
/// Only files directly in `folder` are used. Subfolders are ignored.
/// Rows are sorted by file name, then width, then quality, all ascending.
/// Duplicate widths and qualities are used once.
///
/// A file that cannot be read or decoded is skipped. A width larger than
/// the image is skipped for that file. Each skip is listed in
/// [`Sweep::skipped`] with the reason, and the sweep continues.
///
/// Returns an error, before any file is read, if a list is empty, a width
/// is 0 or a quality is not in 1..=100. Also returns an error if the
/// folder cannot be read.
pub fn sweep(folder: &Path, widths: &[u32], qualities: &[u8]) -> Result<Sweep, Error> {
    let (widths, qualities) = check_lists(widths, qualities)?;
    let paths = list_files(folder)?;

    let mut rows = Vec::new();
    let mut skipped = Vec::new();
    for path in paths {
        let file = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        let data = match fs::read(&path) {
            Ok(data) => data,
            Err(err) => {
                skipped.push(Skip {
                    file,
                    reason: err.to_string(),
                });
                continue;
            }
        };
        let img = match image::load_from_memory(&data) {
            Ok(img) => img,
            Err(err) => {
                skipped.push(Skip {
                    file,
                    reason: err.to_string(),
                });
                continue;
            }
        };

        for &width in &widths {
            if width > img.width() {
                let err = Error::WidthTooLarge {
                    width,
                    original: img.width(),
                };
                skipped.push(Skip {
                    file: file.clone(),
                    reason: err.to_string(),
                });
                continue;
            }
            for &quality in &qualities {
                let start = Instant::now();
                let result = compress(&img, width, quality);
                let encode_ms = start.elapsed().as_secs_f64() * 1000.0;
                match result {
                    Ok(out) => rows.push(SweepRow {
                        file: file.clone(),
                        original_width: img.width(),
                        original_height: img.height(),
                        original_bytes: data.len() as u64,
                        width: out.width,
                        height: out.height,
                        quality,
                        output_bytes: out.jpeg.len(),
                        encode_ms,
                    }),
                    Err(err) => skipped.push(Skip {
                        file: file.clone(),
                        reason: err.to_string(),
                    }),
                }
            }
        }
    }

    Ok(Sweep { rows, skipped })
}

/// Sorts the lists, removes duplicates and checks them: not empty, every
/// width at least 1, every quality in 1..=100.
pub(crate) fn check_lists(widths: &[u32], qualities: &[u8]) -> Result<(Vec<u32>, Vec<u8>), Error> {
    let widths = sorted_unique(widths);
    let qualities = sorted_unique(qualities);
    if widths.is_empty() || qualities.is_empty() {
        return Err(Error::EmptyList);
    }
    if widths.contains(&0) {
        return Err(Error::ZeroWidth);
    }
    if let Some(&quality) = qualities.iter().find(|q| !(1..=100).contains(*q)) {
        return Err(Error::InvalidQuality(quality));
    }
    Ok((widths, qualities))
}

/// The files directly in `folder`, sorted by path. Subfolders are ignored.
pub(crate) fn list_files(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder).map_err(Error::Io)? {
        let path = entry.map_err(Error::Io)?.path();
        if path.is_file() {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn sorted_unique<T: Ord + Copy>(list: &[T]) -> Vec<T> {
    let mut list = list.to_vec();
    list.sort_unstable();
    list.dedup();
    list
}

/// Quotes a CSV field if it contains a comma, a quote or a line break.
/// Quotes inside the field are doubled (RFC 4180).
pub(crate) fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}
