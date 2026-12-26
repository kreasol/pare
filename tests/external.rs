//! Tests for external detectors with the fake detector in
//! examples/fake_detector.rs. No model and no download.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use image::{DynamicImage, Rgb, RgbImage};
use pare::detect::Detection;
use pare::external::{Config, parse_reply, resolve_program};

fn pare_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_pare"))
}

/// `cargo test` builds the examples next to the pare binary.
fn fake_exe() -> PathBuf {
    let dir = pare_exe()
        .parent()
        .expect("pare has a folder")
        .to_path_buf();
    dir.join("examples")
        .join(format!("fake_detector{}", std::env::consts::EXE_SUFFIX))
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

fn write_image(path: &Path, width: u32, height: u32) {
    let img = DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
        Rgb([(x % 256) as u8, (y % 256) as u8, 90])
    }));
    img.save(path).expect("could not write image");
}

/// Writes detector.json in `dir` that runs the fake detector in `mode`.
fn config(dir: &Path, mode: &str, extra: &str) -> PathBuf {
    let path = dir.join("detector.json");
    let exe = fake_exe();
    let text = format!(
        "{{\"command\": [{}, \"{mode}\"]{extra}}}",
        serde_json::to_string(exe.to_str().expect("UTF-8 path")).expect("json")
    );
    fs::write(&path, text).expect("could not write detector.json");
    path
}

/// Runs pare with its temp folder set to `tmp` (TMPDIR on Unix, TMP and
/// TEMP on Windows), so leftover temp folders can be seen.
fn run(args: &[&str], tmp: &Path) -> Output {
    Command::new(pare_exe())
        .args(args)
        .env("TMPDIR", tmp)
        .env("TMP", tmp)
        .env("TEMP", tmp)
        .output()
        .expect("could not start pare")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn s(path: &Path) -> &str {
    path.to_str().expect("UTF-8 path")
}

#[test]
fn detect_external_prints_the_boxes() {
    let dir = empty_dir("ext_detect_ok");
    let tmp = empty_dir("ext_detect_ok_tmp");
    let image = dir.join("a.png");
    write_image(&image, 200, 100);
    let cfg = config(&dir, "ok", "");

    let output = run(&["detect", s(&image), "--external", s(&cfg)], &tmp);

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "class,score,x,y,width,height\nchair,0.900,20.0,20.0,60.0,40.0\ntv,0.800,100.0,10.0,80.0,30.0\n"
    );
    assert!(
        stderr(&output).contains("detector: fake"),
        "{}",
        stderr(&output)
    );
}

fn tune_folder(name: &str) -> PathBuf {
    let dir = empty_dir(name);
    let images = dir.join("images");
    fs::create_dir(&images).expect("mkdir");
    write_image(&images.join("a.png"), 320, 240);
    write_image(&images.join("b.png"), 320, 240);
    dir
}

/// The tune CSV rows without the header.
fn rows(output: &Output) -> Vec<String> {
    stdout(output).lines().skip(1).map(str::to_string).collect()
}

#[test]
fn tune_external_keeps_everything_and_picks_the_cheapest() {
    let dir = tune_folder("ext_tune_ok");
    let tmp = empty_dir("ext_tune_ok_tmp");
    let cfg = config(&dir, "ok", "");
    let images = dir.join("images");

    let output = run(
        &[
            "tune",
            s(&images),
            "--external",
            s(&cfg),
            "320,160",
            "90,50",
            "0.05",
        ],
        &tmp,
    );

    assert!(output.status.success(), "{}", stderr(&output));
    for row in rows(&output) {
        assert!(row.ends_with(",4,0,0,1.0000,0.0000"), "{row}");
    }
    let err = stderr(&output);
    assert!(
        err.contains("self-check: original vs original f1 1.000"),
        "{err}"
    );
    assert!(err.contains("chosen: width 160, quality 50,"), "{err}");
    assert_eq!(
        fs::read_dir(&tmp).expect("tmp").count(),
        0,
        "temp folder left behind"
    );
}

#[test]
fn tune_external_drop_small_loses_the_small_settings() {
    // Below 200 px the fake finds nothing: 2 images x 2 objects = 4 FN.
    let dir = tune_folder("ext_tune_drop_small");
    let tmp = empty_dir("ext_tune_drop_small_tmp");
    let cfg = config(&dir, "drop-small", "");
    let images = dir.join("images");

    let output = run(
        &[
            "tune",
            s(&images),
            "--external",
            s(&cfg),
            "320,160",
            "90,50",
            "0.05",
        ],
        &tmp,
    );

    assert!(output.status.success(), "{}", stderr(&output));
    let rows = rows(&output);
    assert_eq!(rows.len(), 4);
    for row in &rows {
        if row.starts_with("160,") {
            assert!(row.ends_with(",0,0,4,0.0000,1.0000"), "{row}");
        } else {
            assert!(row.ends_with(",4,0,0,1.0000,0.0000"), "{row}");
        }
    }
    assert!(
        stderr(&output).contains("chosen: width 320, quality 50,"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn tune_external_writes_the_per_image_file() {
    let dir = tune_folder("ext_tune_per_image");
    let tmp = empty_dir("ext_tune_per_image_tmp");
    let cfg = config(&dir, "ok", "");
    let images = dir.join("images");
    let per_image = dir.join("per_image.csv");

    let output = run(
        &[
            "tune",
            s(&images),
            "--external",
            s(&cfg),
            "160",
            "50",
            "0.05",
            "--per-image",
            s(&per_image),
        ],
        &tmp,
    );

    assert!(output.status.success(), "{}", stderr(&output));
    let text = fs::read_to_string(&per_image).expect("per-image file");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "image,width,quality,bytes,tp,fp,fn");
    assert_eq!(lines.len(), 3);
    assert!(
        lines[1].starts_with("a.png,160,50,") && lines[1].ends_with(",2,0,0"),
        "{}",
        lines[1]
    );
}

/// Runs detect with a fake in `mode` and returns (exit code, stderr, seconds).
fn detect_with(mode: &str, extra: &str, name: &str) -> (Option<i32>, String, f64) {
    let dir = empty_dir(name);
    let tmp = empty_dir(&format!("{name}_tmp"));
    let image = dir.join("a.png");
    write_image(&image, 64, 48);
    let cfg = config(&dir, mode, extra);
    let start = Instant::now();
    let output = run(&["detect", s(&image), "--external", s(&cfg)], &tmp);
    (
        output.status.code(),
        stderr(&output),
        start.elapsed().as_secs_f64(),
    )
}

#[test]
fn bad_replies_are_errors() {
    let cases = [
        (
            "bad-json",
            "error: detector sent bad JSON for image 1: this is not json",
        ),
        (
            "error-reply",
            "error: detector could not handle image 1: cannot read this image",
        ),
        ("wrong-id", "error: detector reply has id 2, expected 1"),
        (
            "wrong-size",
            "error: detector saw 65x48, expected 64x48 for image 1",
        ),
        (
            "missing-field",
            "error: detector reply for image 1: missing or wrong \"detections\"",
        ),
        (
            "bad-ready",
            "error: detector ready line must have \"protocol\": 1 and \"ready\": true",
        ),
    ];
    for (mode, expected) in cases {
        let (code, err, _) = detect_with(mode, "", &format!("ext_err_{mode}"));
        assert_eq!(code, Some(1), "{mode}: {err}");
        assert!(err.contains(expected), "{mode}: {err}");
    }
}

#[test]
fn a_crash_is_an_error_with_the_exit_status() {
    let (code, err, _) = detect_with("crash-after:0", "", "ext_err_crash");

    assert_eq!(code, Some(1));
    // Unix prints "exit status: 3", Windows "exit code: 3".
    assert!(
        err.contains("error: detector exited (exit status: 3) while handling image 1")
            || err.contains("error: detector exited (exit code: 3) while handling image 1"),
        "{err}"
    );
}

#[test]
fn a_crash_during_tune_is_an_error() {
    let dir = tune_folder("ext_tune_crash");
    let tmp = empty_dir("ext_tune_crash_tmp");
    let cfg = config(&dir, "crash-after:3", "");
    let images = dir.join("images");

    let output = run(
        &[
            "tune",
            s(&images),
            "--external",
            s(&cfg),
            "320",
            "50",
            "0.05",
        ],
        &tmp,
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("while handling image 4"),
        "{}",
        stderr(&output)
    );
    assert_eq!(
        fs::read_dir(&tmp).expect("tmp").count(),
        0,
        "temp folder left behind"
    );
}

#[test]
fn a_slow_detector_times_out_quickly() {
    let (code, err, seconds) = detect_with("slow:5", ", \"timeout_s\": 1", "ext_err_slow");

    assert_eq!(code, Some(1));
    assert!(
        err.contains("error: detector did not answer image 1 within 1 s"),
        "{err}"
    );
    assert!(
        seconds < 4.0,
        "took {seconds} s; the detector was not killed at once"
    );
}

#[test]
fn no_ready_line_times_out() {
    let (code, err, seconds) =
        detect_with("no-ready", ", \"startup_timeout_s\": 1", "ext_err_no_ready");

    assert_eq!(code, Some(1));
    assert!(
        err.contains("error: detector did not send the ready line within 1 s"),
        "{err}"
    );
    assert!(seconds < 4.0, "took {seconds} s");
}

#[test]
fn a_detector_that_logs_a_lot_does_not_block() {
    // 256 KB on stderr per image is more than a pipe buffer; stderr is
    // passed through, so this must not hang.
    let dir = tune_folder("ext_noisy");
    let tmp = empty_dir("ext_noisy_tmp");
    let cfg = config(&dir, "noisy", ", \"timeout_s\": 20");
    let images = dir.join("images");

    let output = run(
        &[
            "tune",
            s(&images),
            "--external",
            s(&cfg),
            "160",
            "50",
            "0.05",
        ],
        &tmp,
    );

    assert!(output.status.success(), "exit {:?}", output.status.code());
}

#[test]
fn a_program_that_cannot_start_is_an_error() {
    let dir = empty_dir("ext_err_start");
    let tmp = empty_dir("ext_err_start_tmp");
    let image = dir.join("a.png");
    write_image(&image, 64, 48);
    let cfg = dir.join("detector.json");
    fs::write(&cfg, r#"{"command": ["./does-not-exist"]}"#).expect("write");

    let output = run(&["detect", s(&image), "--external", s(&cfg)], &tmp);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("error: could not start detector "),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_relative_command_path_is_relative_to_the_config_file() {
    // The fake is copied into <dir>/bin, and pare runs from another folder.
    let dir = empty_dir("ext_relative");
    let tmp = empty_dir("ext_relative_tmp");
    let elsewhere = empty_dir("ext_relative_elsewhere");
    fs::create_dir(dir.join("bin")).expect("mkdir");
    let copy = dir
        .join("bin")
        .join(format!("fake{}", std::env::consts::EXE_SUFFIX));
    fs::copy(fake_exe(), &copy).expect("copy the fake");
    let image = dir.join("a.png");
    write_image(&image, 200, 100);

    for program in ["bin/fake", "./bin/fake"] {
        let program = format!("{program}{}", std::env::consts::EXE_SUFFIX);
        fs::write(
            dir.join("detector.json"),
            format!(r#"{{"command": ["{program}", "ok"]}}"#),
        )
        .expect("write");
        let output = Command::new(pare_exe())
            .args([
                "detect",
                s(&image),
                "--external",
                s(&dir.join("detector.json")),
            ])
            .current_dir(&elsewhere)
            .env("TMPDIR", &tmp)
            .env("TMP", &tmp)
            .env("TEMP", &tmp)
            .output()
            .expect("start pare");
        assert!(output.status.success(), "{program}: {}", stderr(&output));
        assert!(stdout(&output).contains("chair,0.900"), "{program}");
    }
}

#[test]
fn config_rules() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let ok = Config::parse(
        r#"{"command": ["python3", "a.py", "--x"], "timeout_s": 2.5}"#,
        dir,
    )
    .expect("valid");
    assert_eq!(ok.program, PathBuf::from("python3"));
    assert_eq!(ok.args, ["a.py", "--x"]);
    assert_eq!(ok.timeout, Duration::from_millis(2500));
    assert_eq!(ok.startup_timeout, Duration::from_secs(120));

    for (text, expected) in [
        (
            r#"{"command": ["x"], "timeout": 3}"#,
            "unknown key \"timeout\"",
        ),
        (r#"{"command": []}"#, "must start with a program name"),
        (
            r#"{"command": "python3 a.py"}"#,
            "needs \"command\": a list of strings",
        ),
        (r#"{"command": ["x", 3]}"#, "must be a string"),
        (
            r#"{"command": ["x"], "timeout_s": 0}"#,
            "\"timeout_s\" must be a number of seconds above 0",
        ),
        ("not json", "not valid JSON"),
    ] {
        let err = Config::parse(text, dir).expect_err(text).to_string();
        assert!(err.contains(expected), "{text}: {err}");
    }
}

#[test]
fn program_resolution() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    assert_eq!(resolve_program("python3", dir), PathBuf::from("python3"));
    assert_eq!(resolve_program("bin/adapter", dir), dir.join("bin/adapter"));
    assert_eq!(resolve_program("./adapter", dir), dir.join("./adapter"));
    let absolute = dir.join("bin").join("adapter");
    let absolute_text = absolute.to_str().expect("UTF-8 path");
    assert_eq!(resolve_program(absolute_text, dir), absolute);
}

#[test]
fn reply_parsing() {
    let line = r#"{"id": 3, "width": 100, "height": 50, "extra": true,
        "detections": [{"class": "tv", "score": 0.5, "x": -10, "y": 5, "width": 30, "height": 100},
                       {"class": "cup, small", "score": 0.9, "x": 1, "y": 2, "width": 3, "height": 4}]}"#;
    let found = parse_reply(&line.replace('\n', " "), 3, 100, 50).expect("valid reply");
    // Sorted by score; the tv box is clipped to the image.
    assert_eq!(found[0].class, "cup, small");
    assert_eq!(
        found[1],
        Detection {
            class: "tv".to_string(),
            score: 0.5,
            x: 0.0,
            y: 5.0,
            width: 20.0,
            height: 45.0
        }
    );
    assert_eq!(found[0].to_csv(), "\"cup, small\",0.900,1.0,2.0,3.0,4.0");

    let missing = parse_reply(
        r#"{"id": 3, "width": 100, "height": 50, "detections": [{"class": "tv"}]}"#,
        3,
        100,
        50,
    )
    .expect_err("score missing")
    .to_string();
    assert!(missing.contains("detections[0].score"), "{missing}");
}
