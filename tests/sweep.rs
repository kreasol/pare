use std::fs;
use std::path::{Path, PathBuf};

use image::{DynamicImage, Rgb, RgbImage};
use pare::{Error, compress, sweep};

fn gradient(width: u32, height: u32) -> DynamicImage {
    let img = RgbImage::from_fn(width, height, |x, y| {
        Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
    });
    DynamicImage::ImageRgb8(img)
}

/// An empty folder for one test, inside the cargo temp folder.
fn empty_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("could not remove the old test folder");
    }
    fs::create_dir_all(&dir).expect("could not create the test folder");
    dir
}

/// a.png 100x50, b.png 200x100, notes.txt and a subfolder with an image.
fn sample_dir(name: &str) -> PathBuf {
    let dir = empty_dir(name);
    gradient(100, 50)
        .save(dir.join("a.png"))
        .expect("could not write a.png");
    gradient(200, 100)
        .save(dir.join("b.png"))
        .expect("could not write b.png");
    fs::write(dir.join("notes.txt"), "not an image").expect("could not write notes.txt");
    fs::create_dir(dir.join("sub")).expect("could not create sub");
    gradient(10, 10)
        .save(dir.join("sub").join("c.png"))
        .expect("could not write c.png");
    dir
}

fn keys(result: &pare::Sweep) -> Vec<(String, u32, u8)> {
    result
        .rows
        .iter()
        .map(|row| (row.file.clone(), row.width, row.quality))
        .collect()
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).expect("could not read file size").len()
}

#[test]
fn rows_are_sorted_by_file_width_quality() {
    let dir = sample_dir("sweep_order");

    let result = sweep(&dir, &[150, 50], &[90, 50]).expect("sweep failed");

    let expected = vec![
        ("a.png".to_string(), 50, 50),
        ("a.png".to_string(), 50, 90),
        ("b.png".to_string(), 50, 50),
        ("b.png".to_string(), 50, 90),
        ("b.png".to_string(), 150, 50),
        ("b.png".to_string(), 150, 90),
    ];
    assert_eq!(keys(&result), expected);
}

#[test]
fn argument_order_and_duplicates_do_not_change_rows() {
    let dir = sample_dir("sweep_arg_order");

    let first = sweep(&dir, &[150, 50], &[90, 50]).expect("sweep failed");
    let second = sweep(&dir, &[50, 150, 50], &[50, 90, 90]).expect("sweep failed");

    assert_eq!(keys(&first), keys(&second));
}

#[test]
fn row_values_match_compress() {
    let dir = sample_dir("sweep_values");

    let result = sweep(&dir, &[150], &[75]).expect("sweep failed");

    assert_eq!(result.rows.len(), 1);
    let row = &result.rows[0];
    let expected = compress(&gradient(200, 100), 150, 75).expect("compress failed");
    assert_eq!(row.file, "b.png");
    assert_eq!((row.original_width, row.original_height), (200, 100));
    assert_eq!(row.original_bytes, file_len(&dir.join("b.png")));
    assert_eq!((row.width, row.height), (expected.width, expected.height));
    assert_eq!(row.quality, 75);
    assert_eq!(row.output_bytes, expected.jpeg.len());
    assert!(row.encode_ms >= 0.0);
}

#[test]
fn skips_large_width_and_unreadable_file() {
    let dir = sample_dir("sweep_skips");

    let result = sweep(&dir, &[150, 50], &[90, 50]).expect("sweep failed");

    let skipped: Vec<&str> = result.skipped.iter().map(|s| s.file.as_str()).collect();
    assert_eq!(skipped, ["a.png", "notes.txt"]);
    assert_eq!(
        result.skipped[0].reason,
        "width 150 is larger than the original width 100"
    );
    assert!(!result.skipped[1].reason.is_empty());
}

#[test]
fn empty_folder_gives_no_rows() {
    let dir = empty_dir("sweep_empty");

    let result = sweep(&dir, &[50], &[90]).expect("sweep failed");

    assert!(result.rows.is_empty());
    assert!(result.skipped.is_empty());
}

#[test]
fn bad_lists_are_errors() {
    let dir = sample_dir("sweep_bad_lists");

    assert!(matches!(sweep(&dir, &[], &[90]), Err(Error::EmptyList)));
    assert!(matches!(sweep(&dir, &[50], &[]), Err(Error::EmptyList)));
    assert!(matches!(
        sweep(&dir, &[50, 0], &[90]),
        Err(Error::ZeroWidth)
    ));
    assert!(matches!(
        sweep(&dir, &[50], &[90, 101]),
        Err(Error::InvalidQuality(101))
    ));
}

#[test]
fn missing_folder_is_an_error() {
    let dir = empty_dir("sweep_missing").join("nothing-here");

    let result = sweep(&dir, &[50], &[90]);

    assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
}

/// A file name with quotes and how CSV writes it. Windows does not allow `"`
/// in file names, so there the name has no quotes.
#[cfg(unix)]
const QUOTED: (&str, &str) = ("say \"hi\".png", "\"say \"\"hi\"\".png\",20,10,");
#[cfg(not(unix))]
const QUOTED: (&str, &str) = ("say hi.png", "say hi.png,20,10,");

#[test]
fn csv_quotes_commas_and_quotes() {
    let dir = empty_dir("sweep_csv");
    gradient(20, 10)
        .save(dir.join("x,y.png"))
        .expect("could not write x,y.png");
    gradient(20, 10)
        .save(dir.join(QUOTED.0))
        .expect("could not write the quoted name");
    gradient(20, 10)
        .save(dir.join("plain.png"))
        .expect("could not write plain.png");

    let result = sweep(&dir, &[10], &[80]).expect("sweep failed");

    let lines: Vec<String> = result.rows.iter().map(|row| row.to_csv()).collect();
    assert_eq!(lines.len(), 3);
    // Sorted by file name: "plain.png", "say \"hi\".png", "x,y.png".
    assert!(lines[0].starts_with("plain.png,20,10,"), "{}", lines[0]);
    assert!(lines[1].starts_with(QUOTED.1), "{}", lines[1]);
    assert!(lines[2].starts_with("\"x,y.png\",20,10,"), "{}", lines[2]);
}

#[test]
fn csv_line_has_header_columns() {
    let dir = sample_dir("sweep_csv_columns");

    let result = sweep(&dir, &[50], &[90]).expect("sweep failed");

    let header_columns = pare::CSV_HEADER.split(',').count();
    for row in &result.rows {
        assert_eq!(row.to_csv().split(',').count(), header_columns);
    }
}
