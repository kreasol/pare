use std::fs;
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
    assert_eq!(
        stderr,
        "error: usage: pare <image> <width> <quality>\n       pare sweep <folder> <widths> <qualities>\n       pare detect <image> --external <detector.json>\n       pare tune <folder> --external <detector.json> <widths> <qualities> <max_drop> [--per-image <file.csv>]\n"
    );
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

/// An empty folder for one test, inside the cargo temp folder.
fn empty_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("could not remove the old test folder");
    }
    fs::create_dir_all(&dir).expect("could not create the test folder");
    dir
}

/// A file name with a comma and quotes, and how CSV writes it. Windows does
/// not allow `"` in file names, so there it has only a comma.
#[cfg(unix)]
const ODD_NAME: (&str, &str) = ("a, \"x\".png", "\"a, \"\"x\"\".png\"");
#[cfg(not(unix))]
const ODD_NAME: (&str, &str) = ("a, x.png", "\"a, x.png\"");

#[test]
fn sweep_prints_csv_and_skips() {
    let dir = empty_dir("cli_sweep");
    let img = DynamicImage::ImageRgb8(RgbImage::from_fn(120, 80, |x, y| {
        Rgb([x as u8, y as u8, 128])
    }));
    img.save(dir.join("b.png")).expect("could not write b.png");
    img.save(dir.join(ODD_NAME.0))
        .expect("could not write the odd name");
    fs::write(dir.join("notes.txt"), "not an image").expect("could not write notes.txt");
    let dir_arg = dir.to_str().expect("path is not UTF-8");

    let output = run(&["sweep", dir_arg, "200,60", "50,90"]);

    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("output is not UTF-8");
    let lines: Vec<&str> = stdout.lines().collect();
    let bytes = fs::metadata(dir.join("b.png"))
        .expect("could not read b.png")
        .len();
    let q50 = pare::compress(&img, 60, 50)
        .expect("compress failed")
        .jpeg
        .len();
    let q90 = pare::compress(&img, 60, 90)
        .expect("compress failed")
        .jpeg
        .len();
    let expected = [
        pare::CSV_HEADER.to_string(),
        format!("{},120,80,{bytes},60,40,50,{q50}", ODD_NAME.1),
        format!("{},120,80,{bytes},60,40,90,{q90}", ODD_NAME.1),
        format!("b.png,120,80,{bytes},60,40,50,{q50}"),
        format!("b.png,120,80,{bytes},60,40,90,{q90}"),
    ];
    assert_eq!(lines.len(), expected.len(), "{stdout}");
    assert_eq!(lines[0], expected[0]);
    for (line, start) in lines.iter().zip(&expected).skip(1) {
        // The last column is the time, which changes on every run.
        let (rest, ms) = line.rsplit_once(',').expect("line has no comma");
        assert_eq!(rest, start);
        let ms: f64 = ms.parse().expect("time is not a number");
        assert!(ms >= 0.0, "{line}");
    }

    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    let skips: Vec<&str> = stderr.lines().collect();
    assert_eq!(skips.len(), 3, "{stderr}");
    assert_eq!(
        skips[0],
        format!(
            "skip {}: width 200 is larger than the original width 120",
            ODD_NAME.0
        )
    );
    assert_eq!(
        skips[1],
        "skip b.png: width 200 is larger than the original width 120"
    );
    assert!(skips[2].starts_with("skip notes.txt: "), "{stderr}");
}

#[test]
fn sweep_missing_folder_is_an_error() {
    let output = run(&["sweep", "does-not-exist", "60", "80"]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    assert!(
        stderr.starts_with("error: could not read folder does-not-exist: "),
        "{stderr}"
    );
}

#[test]
fn sweep_bad_list_is_an_error() {
    let dir = empty_dir("cli_sweep_bad_list");
    let dir_arg = dir.to_str().expect("path is not UTF-8");

    let output = run(&["sweep", dir_arg, "640,abc", "80"]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    assert!(
        stderr.starts_with("error: width \"abc\" in \"640,abc\" is not a valid number\n"),
        "{stderr}"
    );
}

#[test]
fn old_model_forms_point_to_pare_yolox() {
    let dir = empty_dir("cli_old_forms");
    let dir_arg = dir.to_str().expect("path is not UTF-8");
    let cases: [&[&str]; 3] = [
        &["detect", "a.png", "model.onnx"],
        &["tune", dir_arg, "model.onnx", "320", "50", "0.05"],
        &[
            "tune",
            dir_arg,
            "model.onnx",
            "320",
            "50",
            "0.05",
            "--per-image",
            "x.csv",
        ],
    ];
    for args in cases {
        let output = run(args);

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
        assert_eq!(
            stderr,
            "error: pare runs models only through --external; for YOLOX use pare-yolox (see README)\n",
            "{args:?}"
        );
    }
}

#[test]
fn tune_bad_max_drop_is_an_error() {
    let dir = empty_dir("cli_tune_bad_max_drop");
    let dir_arg = dir.to_str().expect("path is not UTF-8");

    for max_drop in ["1.5", "-0.1", "abc", "NaN"] {
        let output = run(&[
            "tune",
            dir_arg,
            "--external",
            "d.json",
            "320",
            "50",
            max_drop,
        ]);

        assert_eq!(output.status.code(), Some(1), "max_drop {max_drop}");
        let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
        assert!(
            stderr.starts_with(&format!(
                "error: max_drop \"{max_drop}\" is not a number from 0 to 1\n"
            )),
            "{stderr}"
        );
    }
}

#[test]
fn tune_bad_list_is_an_error() {
    let dir = empty_dir("cli_tune_bad_list");
    let dir_arg = dir.to_str().expect("path is not UTF-8");

    let output = run(&[
        "tune",
        dir_arg,
        "--external",
        "d.json",
        "320,x",
        "50",
        "0.05",
    ]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    assert!(
        stderr.starts_with("error: width \"x\" in \"320,x\" is not a valid number\n"),
        "{stderr}"
    );
}

#[test]
fn tune_missing_config_is_an_error() {
    let dir = empty_dir("cli_tune_missing_config");
    let dir_arg = dir.to_str().expect("path is not UTF-8");

    let output = run(&[
        "tune",
        dir_arg,
        "--external",
        "does-not-exist.json",
        "320",
        "50",
        "0.05",
    ]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    assert!(
        stderr.starts_with("error: could not read does-not-exist.json: "),
        "{stderr}"
    );
}

#[test]
fn tune_per_image_without_path_or_with_unknown_flag_prints_usage() {
    let dir = empty_dir("cli_tune_flag_usage");
    let dir_arg = dir.to_str().expect("path is not UTF-8");

    let cases: [&[&str]; 2] = [
        &[
            "tune",
            dir_arg,
            "m.onnx",
            "320",
            "50",
            "0.05",
            "--per-image",
        ],
        &[
            "tune", dir_arg, "m.onnx", "320", "50", "0.05", "--other", "x.csv",
        ],
    ];
    for args in cases {
        let output = run(args);

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
        assert!(stderr.starts_with("error: usage: "), "{args:?}: {stderr}");
    }
}

#[test]
fn tune_unwritable_per_image_file_is_an_error() {
    let dir = empty_dir("cli_tune_unwritable");
    let dir_arg = dir.to_str().expect("path is not UTF-8");
    let bad = dir.join("no-such-folder").join("out.csv");
    let bad = bad.to_str().expect("path is not UTF-8");

    // The file is created before the detector starts, so no detector is needed.
    let output = run(&[
        "tune",
        dir_arg,
        "--external",
        "d.json",
        "320",
        "50",
        "0.05",
        "--per-image",
        bad,
    ]);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("output is not UTF-8");
    assert!(
        stderr.starts_with(&format!("error: could not write {bad}: ")),
        "{stderr}"
    );
}
