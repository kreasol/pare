//! Tests for preprocessing and box decoding. They use made-up model
//! output, so they need no model file and no ONNX Runtime.

use image::{DynamicImage, Rgb, RgbImage};
use pare::Error;
use pare::detect::{COCO_CLASSES, Detection, decode, letterbox};

const SIZE: u32 = 416;
/// Rows of a 416x416 YOLOX output: 52*52 + 26*26 + 13*13.
const ROWS: usize = 3549;
const ROW_LEN: usize = 85;
const CHAIR: usize = 56;
const TV: usize = 62;

fn class_index(name: &str) -> usize {
    COCO_CLASSES
        .iter()
        .position(|c| *c == name)
        .expect("class not found")
}

/// An output where every score is 0.
fn empty_output() -> Vec<f32> {
    vec![0.0; ROWS * ROW_LEN]
}

/// Row number of a grid cell. Levels come in order: stride 8, 16, 32.
fn row_of(stride: usize, grid_x: usize, grid_y: usize) -> usize {
    let mut offset = 0;
    for s in [8, 16, 32] {
        let cells = SIZE as usize / s;
        if s == stride {
            return offset + grid_y * cells + grid_x;
        }
        offset += cells * cells;
    }
    panic!("unknown stride {stride}");
}

/// Sets one row: box values, objectness and one class score.
fn set_row(output: &mut [f32], row: usize, reg: [f32; 4], obj: f32, class: usize, score: f32) {
    let start = row * ROW_LEN;
    output[start..start + 4].copy_from_slice(&reg);
    output[start + 4] = obj;
    output[start + 5 + class] = score;
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn class_list_matches_yolox() {
    assert_eq!(COCO_CLASSES.len(), 80);
    assert_eq!(class_index("chair"), CHAIR);
    assert_eq!(class_index("couch"), 57);
    assert_eq!(class_index("potted plant"), 58);
    assert_eq!(class_index("bed"), 59);
    assert_eq!(class_index("toilet"), 61);
    assert_eq!(class_index("tv"), TV);
}

#[test]
fn letterbox_scales_pads_and_uses_bgr() {
    // 832x416 red image: ratio 0.5, content 416x208 at the top.
    let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(832, 416, Rgb([255, 0, 0])));

    let (input, ratio) = letterbox(&img, SIZE, SIZE);

    assert_eq!(ratio, 0.5);
    let plane = (SIZE * SIZE) as usize;
    assert_eq!(input.len(), 3 * plane);
    let at = |channel: usize, x: usize, y: usize| input[channel * plane + y * SIZE as usize + x];
    // Inside the image: blue = 0, green = 0, red = 255 (BGR order).
    assert_eq!([at(0, 0, 0), at(1, 0, 0), at(2, 0, 0)], [0.0, 0.0, 255.0]);
    assert_eq!(
        [at(0, 415, 207), at(1, 415, 207), at(2, 415, 207)],
        [0.0, 0.0, 255.0]
    );
    // Below the image: gray 114 in all channels.
    assert_eq!([at(0, 0, 208), at(1, 0, 208), at(2, 0, 208)], [114.0; 3]);
    assert_eq!(
        [at(0, 415, 415), at(1, 415, 415), at(2, 415, 415)],
        [114.0; 3]
    );
}

#[test]
fn letterbox_pads_on_the_right_for_tall_images() {
    // 300x600: ratio 416/600, content width int(300 * 0.6933) = 208.
    let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 600, Rgb([0, 0, 255])));

    let (input, ratio) = letterbox(&img, SIZE, SIZE);

    assert_close(ratio, 416.0 / 600.0);
    let at = |channel: usize, x: usize, y: usize| {
        input[channel * SIZE as usize * SIZE as usize + y * SIZE as usize + x]
    };
    assert_eq!([at(0, 207, 415), at(2, 207, 415)], [255.0, 0.0]);
    assert_eq!([at(0, 208, 0), at(1, 208, 0), at(2, 208, 0)], [114.0; 3]);
}

#[test]
fn decode_one_box_at_stride_8() {
    let mut output = empty_output();
    // Cell (3, 2) at stride 8. Center (3.5 * 8, 2.5 * 8) = (28, 20),
    // size (4 * 8, 2 * 8) = (32, 16), so corners (12, 12) to (44, 28).
    set_row(
        &mut output,
        row_of(8, 3, 2),
        [0.5, 0.5, 4f32.ln(), 2f32.ln()],
        0.9,
        CHAIR,
        0.8,
    );

    let detections = decode(&output, SIZE, SIZE, 0.5, 1000, 1000).expect("decode failed");

    // Ratio 0.5: all values are doubled in the original image.
    assert_eq!(detections.len(), 1);
    let d = &detections[0];
    assert_eq!(d.class, "chair");
    assert_close(d.score, 0.72);
    assert_close(d.x, 24.0);
    assert_close(d.y, 24.0);
    assert_close(d.width, 64.0);
    assert_close(d.height, 32.0);
}

#[test]
fn decode_uses_the_grid_of_each_level() {
    let mut output = empty_output();
    // Cell (1, 0) at stride 32: center (1.5 * 32, 0.5 * 32) = (48, 16),
    // size 32 x 32, so corners (32, 0) to (64, 32).
    set_row(
        &mut output,
        row_of(32, 1, 0),
        [0.5, 0.5, 0.0, 0.0],
        1.0,
        TV,
        0.9,
    );
    // Cell (2, 1) at stride 16: center (40, 24), size 16 x 16.
    set_row(
        &mut output,
        row_of(16, 2, 1),
        [0.5, 0.5, 0.0, 0.0],
        1.0,
        CHAIR,
        0.5,
    );

    let detections = decode(&output, SIZE, SIZE, 1.0, 1000, 1000).expect("decode failed");

    let expected = vec![
        Detection {
            class: "tv".to_string(),
            score: 0.9,
            x: 32.0,
            y: 0.0,
            width: 32.0,
            height: 32.0,
        },
        Detection {
            class: "chair".to_string(),
            score: 0.5,
            x: 32.0,
            y: 16.0,
            width: 16.0,
            height: 16.0,
        },
    ];
    // The chair box is inside the tv box, but small: IoU is about 0.27,
    // below 0.45, so both stay. Highest score first.
    assert_eq!(detections, expected);
}

#[test]
fn scores_below_threshold_are_dropped() {
    let mut output = empty_output();
    set_row(
        &mut output,
        row_of(8, 3, 2),
        [0.5, 0.5, 0.0, 0.0],
        1.0,
        CHAIR,
        0.29,
    );

    let detections = decode(&output, SIZE, SIZE, 1.0, 1000, 1000).expect("decode failed");

    assert!(detections.is_empty(), "{detections:?}");
}

#[test]
fn nms_keeps_the_better_of_two_overlapping_boxes() {
    let mut output = empty_output();
    // Two 64x64 boxes, 8 px apart: IoU about 0.78, above 0.45.
    // Different classes: NMS is class-agnostic, so only one stays.
    let reg = [0.5, 0.5, 8f32.ln(), 8f32.ln()];
    set_row(&mut output, row_of(8, 10, 10), reg, 1.0, CHAIR, 0.6);
    set_row(&mut output, row_of(8, 11, 10), reg, 1.0, TV, 0.8);
    // A box far away stays.
    set_row(&mut output, row_of(8, 40, 40), reg, 1.0, CHAIR, 0.5);

    let detections = decode(&output, SIZE, SIZE, 1.0, 1000, 1000).expect("decode failed");

    let classes: Vec<(&str, f32)> = detections
        .iter()
        .map(|d| (d.class.as_str(), d.score))
        .collect();
    assert_eq!(classes, [("tv", 0.8), ("chair", 0.5)]);
}

#[test]
fn boxes_are_clipped_to_the_image() {
    let mut output = empty_output();
    // Cell (0, 0) at stride 32 with a 128x128 box: corners (-48, -48) to (80, 80).
    set_row(
        &mut output,
        row_of(32, 0, 0),
        [0.5, 0.5, 4f32.ln(), 4f32.ln()],
        1.0,
        TV,
        0.9,
    );

    let detections = decode(&output, SIZE, SIZE, 1.0, 60, 70).expect("decode failed");

    assert_eq!(detections.len(), 1);
    let d = &detections[0];
    assert_close(d.x, 0.0);
    assert_close(d.y, 0.0);
    assert_close(d.width, 60.0);
    assert_close(d.height, 70.0);
}

#[test]
fn wrong_output_length_is_an_error() {
    let output = vec![0.0; 100];

    let result = decode(&output, SIZE, SIZE, 1.0, 100, 100);

    assert!(matches!(result, Err(Error::ModelOutput(_))), "{result:?}");
}

#[test]
fn detection_csv_line() {
    let d = Detection {
        class: "potted plant".to_string(),
        score: 0.87654,
        x: 1.25,
        y: 2.0,
        width: 30.06,
        height: 4.0,
    };

    assert_eq!(d.to_csv(), "potted plant,0.877,1.2,2.0,30.1,4.0");
}
