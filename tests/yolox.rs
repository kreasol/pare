//! Tests for the pare-yolox binary (feature "detect") and for the reply
//! format it uses. No model file is needed.

use pare::detect::Detection;
use pare::external::{parse_reply, reply_json};

#[test]
fn reply_json_round_trips_exactly() {
    // Values that are not exact in decimal: they must come back bit for bit.
    let found = vec![
        Detection {
            class: "potted plant".to_string(),
            score: 0.3 + f32::EPSILON,
            x: 1.0 / 3.0,
            y: 100.0 / 7.0,
            width: 100.0 + 1.0 / 128.0,
            height: 0.1,
        },
        Detection {
            class: "tv".to_string(),
            score: 0.25,
            x: 0.0,
            y: 0.0,
            width: 5.0,
            height: 7.5,
        },
    ];

    let back = parse_reply(&reply_json(9, 640, 480, &found), 9, 640, 480).expect("valid reply");

    assert_eq!(back, found);
    for (a, b) in back.iter().zip(&found) {
        assert_eq!(a.x.to_bits(), b.x.to_bits());
        assert_eq!(a.width.to_bits(), b.width.to_bits());
        assert_eq!(a.score.to_bits(), b.score.to_bits());
    }
}

#[cfg(feature = "detect")]
mod with_binary {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    fn yolox() -> PathBuf {
        PathBuf::from(env!("CARGO_BIN_EXE_pare-yolox"))
    }

    fn empty_dir(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        if dir.exists() {
            fs::remove_dir_all(&dir).expect("remove old folder");
        }
        fs::create_dir_all(&dir).expect("create folder");
        dir
    }

    #[test]
    fn no_arguments_prints_usage() {
        let output = Command::new(yolox()).output().expect("start pare-yolox");

        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8(output.stderr).expect("UTF-8"),
            "pare-yolox: usage: pare-yolox <model.onnx>\n"
        );
    }

    #[test]
    fn missing_model_is_an_error_before_the_ready_line() {
        let output = Command::new(yolox())
            .arg("does-not-exist.onnx")
            .output()
            .expect("start pare-yolox");

        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty(), "nothing may reach stdout");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8");
        assert!(
            stderr.starts_with("pare-yolox: could not load model does-not-exist.onnx: "),
            "{stderr}"
        );
    }

    /// pare with PATH set to an empty folder, so only explicit paths work.
    fn detect_with_command(name: &str, program: &str) -> String {
        let dir = empty_dir(name);
        let empty_path = empty_dir(&format!("{name}_path"));
        let copy = dir.join(format!("pare-yolox{}", std::env::consts::EXE_SUFFIX));
        fs::copy(yolox(), &copy).expect("copy pare-yolox");
        let image = dir.join("a.png");
        image::RgbImage::new(32, 32)
            .save(&image)
            .expect("write image");
        fs::write(
            dir.join("detector.json"),
            format!(r#"{{"command": ["{program}", "no-model.onnx"]}}"#),
        )
        .expect("write config");
        let output = Command::new(env!("CARGO_BIN_EXE_pare"))
            .args([
                "detect",
                image.to_str().expect("UTF-8"),
                "--external",
                dir.join("detector.json").to_str().expect("UTF-8"),
            ])
            .env("PATH", &empty_path)
            .output()
            .expect("start pare");
        assert_eq!(output.status.code(), Some(1));
        String::from_utf8(output.stderr).expect("UTF-8")
    }

    #[test]
    fn a_bare_name_is_looked_up_on_path_only() {
        // The copy next to detector.json is not used for a bare name.
        let stderr = detect_with_command("yolox_bare", "pare-yolox");

        assert!(
            stderr.contains("error: could not start detector pare-yolox: "),
            "{stderr}"
        );
    }

    #[test]
    fn dot_slash_starts_the_copy_next_to_the_config() {
        // It starts, then exits because the model is missing.
        let stderr = detect_with_command("yolox_dot_slash", "./pare-yolox");

        assert!(
            stderr.contains("pare-yolox: could not load model no-model.onnx"),
            "{stderr}"
        );
        assert!(
            stderr.contains("error: detector exited (exit status: 1) before the ready line"),
            "{stderr}"
        );
    }
}
