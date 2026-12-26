use std::path::PathBuf;
use std::process::{Command, Output};

use image::{DynamicImage, Rgb, RgbImage};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pare"))
        .args(args)
        .output()
        .expect("could not start the pare binary")
}

fn write_png(name: &str) -> (PathBuf, DynamicImage) {
    let img = DynamicImage::ImageRgb8(RgbImage::from_fn(120, 80, |x, y| {
        Rgb([x as u8, y as u8, 128])
    }));
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    img.save(&path).expect("could not write the test PNG");
    (path, img)
}

#[test]
fn prints_size_and_byte_count() {
    let (path, img) = write_png("cli_input.png");
    let path = path.to_str().expect("path is not UTF-8");

    let output = run(&[path, "60", "80"]);

    assert!(output.status.success(), "{output:?}");
    let expected = pare::compress(&img, 60, 80).expect("compress failed");
    let stdout = String::from_utf8(output.stdout).expect("output is not UTF-8");
    assert_eq!(
        stdout,
        format!(
            "{path}: 120x80 -> 60x40, JPEG quality 80, {} bytes\n",
            expected.jpeg.len()
        )
    );
}

#[test]
fn missing_arguments_print_usage() {
    let output = run(&[]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    assert_eq!(stderr, "error: usage: pare <image> <width> <quality>\n");
}

#[test]
fn missing_file_is_an_error() {
    let output = run(&["does-not-exist.png", "60", "80"]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    assert!(
        stderr.starts_with("error: could not open does-not-exist.png:"),
        "{stderr}"
    );
}

#[test]
fn width_larger_than_original_is_an_error() {
    let (path, _) = write_png("cli_upscale.png");
    let path = path.to_str().expect("path is not UTF-8");

    let output = run(&[path, "121", "80"]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    assert_eq!(
        stderr,
        "error: width 121 is larger than the original width 120\n"
    );
}
