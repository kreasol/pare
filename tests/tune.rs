//! Tests for matching, scoring and choosing. They use made-up detections,
//! so they need no model file and no ONNX Runtime.

use pare::detect::Detection;
use pare::tune::{ImageResult, Score, SettingResult, add_up, capped_width, choose, scale, score};

fn det(class: &'static str, score: f32, x: f32, y: f32, width: f32, height: f32) -> Detection {
    Detection {
        class: class.to_string(),
        score,
        x,
        y,
        width,
        height,
    }
}

fn setting(
    width: u32,
    quality: u8,
    total_bytes: u64,
    tp: usize,
    fp: usize,
    fn_: usize,
) -> SettingResult {
    SettingResult {
        width,
        quality,
        images_capped: 0,
        total_bytes,
        score: Score { tp, fp, fn_ },
    }
}

fn reference() -> Vec<Detection> {
    vec![
        det("chair", 0.9, 10.0, 10.0, 100.0, 100.0),
        det("tv", 0.8, 200.0, 50.0, 80.0, 60.0),
        det("bed", 0.5, 0.0, 200.0, 300.0, 100.0),
    ]
}

#[test]
fn reference_against_itself_is_f1_one() {
    let r = reference();

    let s = score(&r, &r);

    assert_eq!(
        s,
        Score {
            tp: 3,
            fp: 0,
            fn_: 0
        }
    );
    assert_eq!(s.f1(), 1.0);
    assert_eq!(s.f1_drop(), 0.0);
}

#[test]
fn nothing_against_nothing_is_f1_one() {
    let s = score(&[], &[]);

    assert_eq!(s, Score::default());
    assert_eq!(s.f1(), 1.0);
}

#[test]
fn shifted_box_is_fp_and_fn() {
    // Same size, shifted by 60 of 100 px: IoU = 40 / 160 = 0.25.
    let r = vec![det("chair", 0.9, 0.0, 0.0, 100.0, 100.0)];
    let c = vec![det("chair", 0.9, 60.0, 0.0, 100.0, 100.0)];

    assert_eq!(
        score(&r, &c),
        Score {
            tp: 0,
            fp: 1,
            fn_: 1
        }
    );
}

#[test]
fn small_shift_still_matches() {
    // Shifted by 20 px: IoU = 80 / 120 = 0.67.
    let r = vec![det("chair", 0.9, 0.0, 0.0, 100.0, 100.0)];
    let c = vec![det("chair", 0.7, 20.0, 0.0, 100.0, 100.0)];

    assert_eq!(
        score(&r, &c),
        Score {
            tp: 1,
            fp: 0,
            fn_: 0
        }
    );
}

#[test]
fn other_class_is_fp_and_fn() {
    let r = vec![det("chair", 0.9, 0.0, 0.0, 100.0, 100.0)];
    let c = vec![det("couch", 0.9, 0.0, 0.0, 100.0, 100.0)];

    assert_eq!(
        score(&r, &c),
        Score {
            tp: 0,
            fp: 1,
            fn_: 1
        }
    );
}

#[test]
fn one_reference_object_matches_once() {
    let r = vec![det("chair", 0.9, 0.0, 0.0, 100.0, 100.0)];
    let c = vec![
        det("chair", 0.6, 0.0, 0.0, 100.0, 100.0),
        det("chair", 0.8, 5.0, 0.0, 100.0, 100.0),
    ];

    assert_eq!(
        score(&r, &c),
        Score {
            tp: 1,
            fp: 1,
            fn_: 0
        }
    );
}

#[test]
fn f1_with_known_counts() {
    let s = Score {
        tp: 3,
        fp: 1,
        fn_: 2,
    };

    // 2 * 3 / (2 * 3 + 1 + 2) = 6 / 9.
    assert!((s.f1() - 6.0 / 9.0).abs() < 1e-12);
}

#[test]
fn scores_add_up() {
    let mut total = Score {
        tp: 1,
        fp: 2,
        fn_: 3,
    };
    total.add(Score {
        tp: 10,
        fp: 20,
        fn_: 30,
    });

    assert_eq!(
        total,
        Score {
            tp: 11,
            fp: 22,
            fn_: 33
        }
    );
}

#[test]
fn scale_brings_boxes_back_to_original_pixels() {
    // Found at 320x240 in a 640x480 original: factor 2 in x and y.
    let found = vec![det("tv", 0.7, 10.0, 20.0, 30.0, 40.0)];

    let scaled = scale(&found, 2.0, 2.0);

    assert_eq!(scaled, vec![det("tv", 0.7, 20.0, 40.0, 60.0, 80.0)]);
}

#[test]
fn scale_uses_x_and_y_separately() {
    let found = vec![det("tv", 0.7, 10.0, 10.0, 10.0, 10.0)];

    let scaled = scale(&found, 2.0, 3.0);

    assert_eq!(scaled, vec![det("tv", 0.7, 20.0, 30.0, 20.0, 30.0)]);
}

#[test]
fn width_is_capped_to_the_image() {
    assert_eq!(capped_width(640, 500), (500, true));
    assert_eq!(capped_width(320, 500), (320, false));
    assert_eq!(capped_width(500, 500), (500, false));
}

#[test]
fn choose_takes_the_cheapest_good_enough_setting() {
    let rows = vec![
        setting(640, 90, 9000, 10, 0, 0), // f1 1.00, expensive
        setting(320, 50, 3000, 9, 1, 1),  // f1 0.90, cheapest good enough
        setting(128, 10, 1000, 5, 5, 5),  // f1 0.50, too bad
    ];

    let chosen = choose(&rows, 0.10).expect("nothing chosen");

    assert_eq!((chosen.width, chosen.quality), (320, 50));
}

#[test]
fn choose_accepts_drop_exactly_at_the_limit() {
    // f1 = 38 / 40 = 0.95, drop = 0.05.
    let rows = vec![setting(320, 50, 3000, 19, 1, 1)];

    assert!(choose(&rows, 0.05).is_some());
}

#[test]
fn choose_breaks_ties_by_f1_then_width() {
    let rows = vec![
        setting(320, 50, 3000, 9, 1, 1),
        setting(256, 75, 3000, 10, 0, 0),
        setting(416, 30, 3000, 10, 0, 0),
    ];

    let chosen = choose(&rows, 0.5).expect("nothing chosen");

    assert_eq!((chosen.width, chosen.quality), (416, 30));
}

#[test]
fn choose_returns_none_if_nothing_is_good_enough() {
    let rows = vec![setting(320, 50, 3000, 9, 1, 1)];

    assert!(choose(&rows, 0.05).is_none());
}

#[test]
fn max_drop_zero_needs_f1_one() {
    let rows = vec![
        setting(320, 50, 3000, 9, 1, 0),
        setting(640, 90, 9000, 10, 0, 0),
    ];

    let chosen = choose(&rows, 0.0).expect("nothing chosen");

    assert_eq!(chosen.width, 640);
}

#[test]
fn csv_line() {
    let row = SettingResult {
        width: 320,
        quality: 50,
        images_capped: 2,
        total_bytes: 123456,
        score: Score {
            tp: 3,
            fp: 1,
            fn_: 2,
        },
    };

    assert_eq!(row.to_csv(), "320,50,2,123456,3,1,2,0.6667,0.3333");
}

fn image_result(image: &str, bytes: u64, tp: usize, fp: usize, fn_: usize) -> ImageResult {
    ImageResult {
        image: image.to_string(),
        width: 320,
        quality: 50,
        bytes,
        score: Score { tp, fp, fn_ },
    }
}

#[test]
fn image_csv_line_quotes_the_name() {
    assert_eq!(
        image_result("a.jpg", 1234, 3, 1, 2).to_csv(),
        "a.jpg,320,50,1234,3,1,2"
    );
    assert_eq!(
        image_result("x, \"y\".jpg", 1, 0, 0, 0).to_csv(),
        "\"x, \"\"y\"\".jpg\",320,50,1,0,0,0"
    );
}

#[test]
fn per_image_results_add_up_to_the_setting() {
    let per_image = vec![
        image_result("a.jpg", 1000, 3, 1, 0),
        image_result("b.jpg", 2500, 0, 2, 4),
        image_result("c.jpg", 500, 1, 0, 0),
    ];

    let total = add_up(320, 50, 1, &per_image);

    assert_eq!(
        total,
        SettingResult {
            width: 320,
            quality: 50,
            images_capped: 1,
            total_bytes: 4000,
            score: Score {
                tp: 4,
                fp: 3,
                fn_: 4
            },
        }
    );
}
