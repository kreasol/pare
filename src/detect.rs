//! Object detection with a YOLOX model (ONNX).
//!
//! Preprocessing and box decoding follow the official YOLOX ONNX demo:
//! `demo/ONNXRuntime/onnx_inference.py`, `yolox/data/data_augment.py`
//! (`preproc`) and `yolox/utils/demo_utils.py` in
//! <https://github.com/Megvii-BaseDetection/YOLOX>.
//!
//! The parts here do not need ONNX Runtime, so they are always built and
//! tested.

use std::path::Path;

use image::DynamicImage;
use image::imageops::FilterType;

use crate::{Error, csv_field};

/// The 80 COCO class names, in the order of the YOLOX model output.
/// Copied from `yolox/data/datasets/coco_classes.py`.
pub const COCO_CLASSES: [&str; 80] = [
    "person",
    "bicycle",
    "car",
    "motorcycle",
    "airplane",
    "bus",
    "train",
    "truck",
    "boat",
    "traffic light",
    "fire hydrant",
    "stop sign",
    "parking meter",
    "bench",
    "bird",
    "cat",
    "dog",
    "horse",
    "sheep",
    "cow",
    "elephant",
    "bear",
    "zebra",
    "giraffe",
    "backpack",
    "umbrella",
    "handbag",
    "tie",
    "suitcase",
    "frisbee",
    "skis",
    "snowboard",
    "sports ball",
    "kite",
    "baseball bat",
    "baseball glove",
    "skateboard",
    "surfboard",
    "tennis racket",
    "bottle",
    "wine glass",
    "cup",
    "fork",
    "knife",
    "spoon",
    "bowl",
    "banana",
    "apple",
    "sandwich",
    "orange",
    "broccoli",
    "carrot",
    "hot dog",
    "pizza",
    "donut",
    "cake",
    "chair",
    "couch",
    "potted plant",
    "bed",
    "dining table",
    "toilet",
    "tv",
    "laptop",
    "mouse",
    "remote",
    "keyboard",
    "cell phone",
    "microwave",
    "oven",
    "toaster",
    "sink",
    "refrigerator",
    "book",
    "clock",
    "vase",
    "scissors",
    "teddy bear",
    "hair drier",
    "toothbrush",
];

/// Objects with a lower score are dropped. The YOLOX demo draws only
/// boxes with a score of at least 0.3.
pub const SCORE_THRESHOLD: f32 = 0.3;

/// Non-maximum suppression drops a box that overlaps a better box by more
/// than this IoU. Same value as the YOLOX demo.
pub const NMS_THRESHOLD: f32 = 0.45;

/// The gray value YOLOX uses for padding.
const PAD_VALUE: f32 = 114.0;

/// Values per output row: 4 box values, 1 objectness, 80 class scores.
const ROW_LEN: usize = 5 + COCO_CLASSES.len();

/// The strides of the three YOLOX output levels.
const STRIDES: [usize; 3] = [8, 16, 32];

/// One detected object. The box is in pixels of the image the detector got.
#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    pub class: String,
    pub score: f32,
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The header line of the CSV that [`Detection::to_csv`] writes.
pub const DETECTION_CSV_HEADER: &str = "class,score,x,y,width,height";

impl Detection {
    /// One CSV line in the column order of [`DETECTION_CSV_HEADER`].
    pub fn to_csv(&self) -> String {
        format!(
            "{},{:.3},{:.1},{:.1},{:.1},{:.1}",
            csv_field(&self.class),
            self.score,
            self.x,
            self.y,
            self.width,
            self.height
        )
    }
}

/// What a detector gets for one image: the decoded image and its file.
pub struct Frame<'a> {
    pub image: &'a DynamicImage,
    pub file: FrameFile<'a>,
}

/// Where the image of a [`Frame`] is stored.
pub enum FrameFile<'a> {
    /// A file on disk, for example the original image.
    Path(&'a Path),
    /// JPEG bytes in memory, for example a compressed setting in tune.
    Jpeg(&'a [u8]),
}

/// A box detector: the YOLOX ONNX [`Detector`] (with the `detect` feature)
/// or an external program ([`crate::external::ExternalDetector`]).
pub trait Detect {
    /// Finds objects in the frame. Boxes are in pixels of `frame.image`.
    fn detect(&mut self, frame: &Frame) -> Result<Vec<Detection>, Error>;
}

/// Turns an image into the model input, like YOLOX `preproc`.
///
/// The image is scaled by `ratio = min(height / image height, width / image
/// width)` with the `Triangle` filter, placed in the top-left corner, and
/// the rest is filled with gray 114. Channels are in BGR order (OpenCV
/// order), laid out as 3 planes of `height` rows and `width` columns.
/// Values are 0 to 255, not normalized.
///
/// Returns the input values and the ratio.
pub fn letterbox(img: &DynamicImage, width: u32, height: u32) -> (Vec<f32>, f32) {
    let ratio = f64::min(
        f64::from(height) / f64::from(img.height()),
        f64::from(width) / f64::from(img.width()),
    );
    // Truncate like int() in the YOLOX code, but keep at least 1 pixel.
    let new_width = ((f64::from(img.width()) * ratio) as u32).max(1);
    let new_height = ((f64::from(img.height()) * ratio) as u32).max(1);
    let resized = img
        .resize_exact(new_width, new_height, FilterType::Triangle)
        .to_rgb8();

    let (width, height) = (width as usize, height as usize);
    let plane = width * height;
    let mut input = vec![PAD_VALUE; 3 * plane];
    for (x, y, pixel) in resized.enumerate_pixels() {
        let index = y as usize * width + x as usize;
        let [r, g, b] = pixel.0;
        input[index] = f32::from(b);
        input[plane + index] = f32::from(g);
        input[2 * plane + index] = f32::from(r);
    }
    (input, ratio as f32)
}

/// Turns the raw YOLOX output into detections, like the YOLOX demo.
///
/// `output` is the model output for one image: one row of 85 values for
/// each grid cell of the three levels (strides 8, 16, 32). `width` and
/// `height` are the model input size, `ratio` comes from [`letterbox`],
/// and `image_width` and `image_height` are the original image size.
///
/// Steps: decode each box with its grid cell and stride, score = objectness
/// x best class score, drop scores below [`SCORE_THRESHOLD`], scale back by
/// `ratio`, class-agnostic NMS with [`NMS_THRESHOLD`], then clip the boxes
/// to the image. The result is sorted by score, highest first.
pub fn decode(
    output: &[f32],
    width: u32,
    height: u32,
    ratio: f32,
    image_width: u32,
    image_height: u32,
) -> Result<Vec<Detection>, Error> {
    let (width, height) = (width as usize, height as usize);
    let rows: usize = STRIDES
        .iter()
        .map(|stride| (width / stride) * (height / stride))
        .sum();
    if output.len() != rows * ROW_LEN {
        return Err(Error::ModelOutput(format!(
            "expected {rows} x {ROW_LEN} = {} values for a {width}x{height} input, got {}",
            rows * ROW_LEN,
            output.len()
        )));
    }

    let mut candidates = Vec::new();
    let mut row_index = 0;
    for stride in STRIDES {
        for grid_y in 0..height / stride {
            for grid_x in 0..width / stride {
                let row = &output[row_index * ROW_LEN..(row_index + 1) * ROW_LEN];
                row_index += 1;

                let mut class = 0;
                for (i, &score) in row[5..].iter().enumerate() {
                    if score > row[5 + class] {
                        class = i;
                    }
                }
                let score = row[4] * row[5 + class];
                if score < SCORE_THRESHOLD {
                    continue;
                }

                let stride = stride as f32;
                let center_x = (row[0] + grid_x as f32) * stride;
                let center_y = (row[1] + grid_y as f32) * stride;
                let box_width = row[2].exp() * stride;
                let box_height = row[3].exp() * stride;
                candidates.push(Candidate {
                    x1: (center_x - box_width / 2.0) / ratio,
                    y1: (center_y - box_height / 2.0) / ratio,
                    x2: (center_x + box_width / 2.0) / ratio,
                    y2: (center_y + box_height / 2.0) / ratio,
                    score,
                    class,
                });
            }
        }
    }

    // Best score first. NMS keeps a box only if no better box overlaps it.
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Candidate> = Vec::new();
    for candidate in candidates {
        if !kept.iter().any(|k| iou(k, &candidate) > NMS_THRESHOLD) {
            kept.push(candidate);
        }
    }

    let max_x = image_width as f32;
    let max_y = image_height as f32;
    Ok(kept
        .into_iter()
        .map(|c| {
            let (x1, x2) = (c.x1.clamp(0.0, max_x), c.x2.clamp(0.0, max_x));
            let (y1, y2) = (c.y1.clamp(0.0, max_y), c.y2.clamp(0.0, max_y));
            Detection {
                class: COCO_CLASSES[c.class].to_string(),
                score: c.score,
                x: x1,
                y: y1,
                width: x2 - x1,
                height: y2 - y1,
            }
        })
        .collect())
}

/// A box before NMS, given by its corners in original image pixels.
struct Candidate {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    score: f32,
    class: usize,
}

/// Intersection over union of two boxes. Like the YOLOX demo, a box covers
/// `x2 - x1 + 1` pixels in width.
fn iou(a: &Candidate, b: &Candidate) -> f32 {
    let area_a = (a.x2 - a.x1 + 1.0) * (a.y2 - a.y1 + 1.0);
    let area_b = (b.x2 - b.x1 + 1.0) * (b.y2 - b.y1 + 1.0);
    let w = (a.x2.min(b.x2) - a.x1.max(b.x1) + 1.0).max(0.0);
    let h = (a.y2.min(b.y2) - a.y1.max(b.y1) + 1.0).max(0.0);
    let inter = w * h;
    inter / (area_a + area_b - inter)
}

/// A YOLOX model loaded with ONNX Runtime.
///
/// Needs the `detect` cargo feature.
#[cfg(feature = "detect")]
pub struct Detector {
    session: ort::session::Session,
    width: u32,
    height: u32,
}

#[cfg(feature = "detect")]
impl Detector {
    /// Loads a YOLOX ONNX model, for example `yolox_nano.onnx` from the
    /// official YOLOX release 0.1.1rc0. The input size is read from the
    /// model (416x416 for Nano and Tiny).
    pub fn new(model: &std::path::Path) -> Result<Detector, Error> {
        let environment = ort::init().build().map_err(Error::Ort)?;
        let session = ort::session::Session::builder(&environment)
            .map_err(Error::Ort)?
            .commit_from_file(model)
            .map_err(Error::Ort)?;

        let input = session
            .inputs()
            .first()
            .ok_or_else(|| Error::ModelOutput("the model has no input".to_string()))?;
        let shape = input
            .dtype()
            .tensor_shape()
            .ok_or_else(|| Error::ModelOutput("the model input is not a tensor".to_string()))?;
        let (width, height) = match **shape {
            [1, 3, height, width] if height > 0 && width > 0 => (width as u32, height as u32),
            _ => {
                return Err(Error::ModelOutput(format!(
                    "expected an input of shape [1, 3, height, width], got {shape}"
                )));
            }
        };

        Ok(Detector {
            session,
            width,
            height,
        })
    }

    /// Finds objects in `img`. See [`letterbox`] and [`decode`] for the steps.
    pub fn detect_image(&mut self, img: &DynamicImage) -> Result<Vec<Detection>, Error> {
        let (input, ratio) = letterbox(img, self.width, self.height);
        let shape = [1, 3, self.height as usize, self.width as usize];
        let tensor = ort::value::Tensor::from_array((shape, input)).map_err(Error::Ort)?;
        let outputs = self.session.run(ort::inputs![tensor]).map_err(Error::Ort)?;
        let (_, output) = outputs[0].try_extract_tensor::<f32>().map_err(Error::Ort)?;
        decode(
            output,
            self.width,
            self.height,
            ratio,
            img.width(),
            img.height(),
        )
    }
}

#[cfg(feature = "detect")]
impl Detect for Detector {
    fn detect(&mut self, frame: &Frame) -> Result<Vec<Detection>, Error> {
        self.detect_image(frame.image)
    }
}
