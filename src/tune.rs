//! Find the cheapest compression setting that keeps a detector's results.
//!
//! The reference is what the detector finds on the original images. For
//! each setting (width and JPEG quality), every image is compressed,
//! decoded and detected again, and the result is matched against the
//! reference. The parts here that do not need ONNX Runtime are always
//! built and tested.

use crate::detect::Detection;

/// A detection matches a reference object of the same class if their IoU
/// is at least this value.
pub const MATCH_IOU: f32 = 0.5;

/// Counts from matching detections against a reference.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Score {
    /// True positives: detections that match a reference object.
    pub tp: usize,
    /// False positives: detections that match nothing.
    pub fp: usize,
    /// False negatives: reference objects that nothing matched.
    /// (`fn` alone is a Rust keyword.)
    pub fn_: usize,
}

impl Score {
    /// Adds the counts of `other` to these counts.
    pub fn add(&mut self, other: Score) {
        self.tp += other.tp;
        self.fp += other.fp;
        self.fn_ += other.fn_;
    }

    /// F1 = 2 TP / (2 TP + FP + FN). It is 1 when there is nothing to find
    /// and nothing was found.
    pub fn f1(&self) -> f64 {
        let denominator = 2 * self.tp + self.fp + self.fn_;
        if denominator == 0 {
            1.0
        } else {
            (2 * self.tp) as f64 / denominator as f64
        }
    }

    /// drop = 1 - F1.
    pub fn f1_drop(&self) -> f64 {
        1.0 - self.f1()
    }
}

/// Matches `candidate` against `reference`: same class, IoU at least
/// [`MATCH_IOU`], each reference object used once, best score first.
pub fn score(reference: &[Detection], candidate: &[Detection]) -> Score {
    let mut order: Vec<&Detection> = candidate.iter().collect();
    order.sort_by(|a, b| b.score.total_cmp(&a.score));

    let mut used = vec![false; reference.len()];
    let mut result = Score::default();
    for c in order {
        let mut best: Option<usize> = None;
        let mut best_iou = MATCH_IOU;
        for (i, r) in reference.iter().enumerate() {
            if used[i] || r.class != c.class {
                continue;
            }
            let value = iou(r, c);
            if value >= best_iou {
                best = Some(i);
                best_iou = value;
            }
        }
        match best {
            Some(i) => {
                used[i] = true;
                result.tp += 1;
            }
            None => result.fp += 1,
        }
    }
    result.fn_ = used.iter().filter(|u| !**u).count();
    result
}

/// Intersection over union of two boxes. Plain IoU, as in COCO.
fn iou(a: &Detection, b: &Detection) -> f32 {
    let w = ((a.x + a.width).min(b.x + b.width) - a.x.max(b.x)).max(0.0);
    let h = ((a.y + a.height).min(b.y + b.height) - a.y.max(b.y)).max(0.0);
    let inter = w * h;
    let union = a.width * a.height + b.width * b.height - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

/// Multiplies every box by `sx` in x and `sy` in y. Used to bring boxes
/// from a compressed image back to original image pixels.
pub fn scale(detections: &[Detection], sx: f32, sy: f32) -> Vec<Detection> {
    detections
        .iter()
        .map(|d| Detection {
            x: d.x * sx,
            y: d.y * sy,
            width: d.width * sx,
            height: d.height * sy,
            ..d.clone()
        })
        .collect()
}

/// The width an image gets in a setting: `width`, but never more than the
/// image width (pare does not upscale). The second value is true if the
/// width was capped.
pub fn capped_width(width: u32, image_width: u32) -> (u32, bool) {
    if width > image_width {
        (image_width, true)
    } else {
        (width, false)
    }
}

/// The header line of the CSV that [`SettingResult::to_csv`] writes.
pub const TUNE_CSV_HEADER: &str = "width,quality,images_capped,total_bytes,tp,fp,fn,f1,drop";

/// The result of one setting over all images.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingResult {
    pub width: u32,
    pub quality: u8,
    /// How many images were narrower than `width` and kept their width.
    pub images_capped: usize,
    /// Sum of the JPEG sizes of all images in bytes.
    pub total_bytes: u64,
    /// Counts added up over all images.
    pub score: Score,
}

impl SettingResult {
    /// One CSV line in the column order of [`TUNE_CSV_HEADER`].
    pub fn to_csv(&self) -> String {
        format!(
            "{},{},{},{},{},{},{},{:.4},{:.4}",
            self.width,
            self.quality,
            self.images_capped,
            self.total_bytes,
            self.score.tp,
            self.score.fp,
            self.score.fn_,
            self.score.f1(),
            self.score.f1_drop()
        )
    }
}

/// Picks the setting with the smallest total bytes whose drop is at most
/// `max_drop`. On a tie, the higher F1 wins, then the larger width.
/// Returns `None` if no setting is good enough.
///
/// A tiny tolerance (1e-9) keeps a drop of exactly `max_drop` from being
/// rejected because of float rounding, for example 1 - 0.95.
pub fn choose(results: &[SettingResult], max_drop: f64) -> Option<&SettingResult> {
    results
        .iter()
        .filter(|r| r.score.f1_drop() <= max_drop + 1e-9)
        .min_by(|a, b| {
            a.total_bytes
                .cmp(&b.total_bytes)
                .then(b.score.f1().total_cmp(&a.score.f1()))
                .then(b.width.cmp(&a.width))
        })
}

#[cfg(feature = "detect")]
pub use with_model::{Tune, tune};

#[cfg(feature = "detect")]
mod with_model {
    use std::fs;
    use std::path::Path;

    use image::{DynamicImage, ImageFormat};

    use super::{Score, SettingResult, capped_width, scale, score};
    use crate::detect::{Detection, Detector};
    use crate::{Error, Skip, check_lists, compress, list_files};

    /// The result of [`tune`].
    #[derive(Debug)]
    pub struct Tune {
        /// One result per setting, sorted by width, then quality.
        pub rows: Vec<SettingResult>,
        /// Files that could not be read or decoded. They are left out of
        /// every setting.
        pub skipped: Vec<Skip>,
        /// The originals detected a second time, matched against the
        /// reference. Always F1 = 1, or [`tune`] returns an error.
        pub self_check: Score,
        /// Number of images used.
        pub images: usize,
        /// Number of objects in the reference.
        pub reference_objects: usize,
        /// Sum of the original file sizes in bytes.
        pub original_bytes: u64,
    }

    struct Image {
        img: DynamicImage,
        reference: Vec<Detection>,
    }

    /// Runs every width and quality on every image in `folder` and
    /// matches the detections against the detections on the originals.
    ///
    /// The lists are checked like in [`crate::sweep`]. A width larger
    /// than an image is capped to the image width, so every setting uses
    /// the same images. Boxes are scaled back to original pixels before
    /// matching.
    pub fn tune(
        folder: &Path,
        detector: &mut Detector,
        widths: &[u32],
        qualities: &[u8],
    ) -> Result<Tune, Error> {
        let (widths, qualities) = check_lists(widths, qualities)?;

        let mut images = Vec::new();
        let mut skipped = Vec::new();
        let mut original_bytes = 0;
        for path in list_files(folder)? {
            let file = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let decoded = fs::read(&path)
                .map_err(|err| err.to_string())
                .and_then(|data| {
                    let img = image::load_from_memory(&data).map_err(|err| err.to_string())?;
                    Ok((data.len() as u64, img))
                });
            match decoded {
                Ok((bytes, img)) => {
                    original_bytes += bytes;
                    let reference = detector.detect(&img)?;
                    images.push(Image { img, reference });
                }
                Err(reason) => skipped.push(Skip { file, reason }),
            }
        }

        // Detecting the originals again must give exactly the reference.
        let mut self_check = Score::default();
        for image in &images {
            let again = detector.detect(&image.img)?;
            self_check.add(score(&image.reference, &again));
        }
        if self_check.f1() != 1.0 {
            return Err(Error::NotDeterministic(format!(
                "original vs original gave tp {}, fp {}, fn {}",
                self_check.tp, self_check.fp, self_check.fn_
            )));
        }

        let mut rows = Vec::new();
        for &width in &widths {
            for &quality in &qualities {
                let mut result = SettingResult {
                    width,
                    quality,
                    images_capped: 0,
                    total_bytes: 0,
                    score: Score::default(),
                };
                for image in &images {
                    let (image_width, capped) = capped_width(width, image.img.width());
                    if capped {
                        result.images_capped += 1;
                    }
                    let out = compress(&image.img, image_width, quality)?;
                    result.total_bytes += out.jpeg.len() as u64;
                    let small = image::load_from_memory_with_format(&out.jpeg, ImageFormat::Jpeg)
                        .map_err(Error::Image)?;
                    let found = detector.detect(&small)?;
                    let sx = image.img.width() as f32 / out.width as f32;
                    let sy = image.img.height() as f32 / out.height as f32;
                    result
                        .score
                        .add(score(&image.reference, &scale(&found, sx, sy)));
                }
                rows.push(result);
            }
        }

        Ok(Tune {
            rows,
            skipped,
            self_check,
            images: images.len(),
            reference_objects: images.iter().map(|i| i.reference.len()).sum(),
            original_bytes,
        })
    }
}
