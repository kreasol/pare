//! A fake external detector for pare's tests. It speaks protocol 1 but runs
//! no model: it reads only the image size and answers by mode.
//!
//! Usage: fake_detector <mode>
//!
//! Modes: ok, drop-small, bad-json, error-reply, wrong-id, wrong-size,
//! missing-field, crash-after:N, slow:SECONDS, no-ready, bad-ready, noisy.
//!
//! In "ok" every image gets the same two boxes in relative positions, so
//! a compressed image gives the same boxes as the original after scaling.

use std::io::{self, BufRead, Write};
use std::process;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

fn boxes(width: f64, height: f64) -> Value {
    json!([
        {"class": "chair", "score": 0.9,
         "x": 0.1 * width, "y": 0.2 * height, "width": 0.3 * width, "height": 0.4 * height},
        {"class": "tv", "score": 0.8,
         "x": 0.5 * width, "y": 0.1 * height, "width": 0.4 * width, "height": 0.3 * height}
    ])
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "ok".to_string());
    let crash_after: Option<u64> = mode
        .strip_prefix("crash-after:")
        .and_then(|n| n.parse().ok());
    let slow: Option<u64> = mode.strip_prefix("slow:").and_then(|n| n.parse().ok());

    let stdout = io::stdout();
    let mut out = stdout.lock();
    match mode.as_str() {
        "no-ready" => {}
        "bad-ready" => {
            writeln!(out, "{}", json!({"protocol": 2, "ready": true})).expect("write");
            out.flush().expect("flush");
        }
        _ => {
            eprintln!("fake detector: starting in mode {mode}");
            writeln!(
                out,
                "{}",
                json!({"protocol": 1, "ready": true, "name": "fake"})
            )
            .expect("write");
            out.flush().expect("flush");
        }
    }

    for (handled, line) in (0u64..).zip(io::stdin().lock().lines()) {
        let line = line.expect("read stdin");
        let request: Value = serde_json::from_str(&line).expect("request is JSON");
        let id = request["id"].as_u64().expect("id");
        let path = request["image"].as_str().expect("image");
        if crash_after == Some(handled) {
            eprintln!("fake detector: crashing on purpose");
            process::exit(3);
        }
        if let Some(seconds) = slow {
            thread::sleep(Duration::from_secs(seconds));
        }
        if mode == "noisy" {
            eprintln!("{}", "x".repeat(256 * 1024));
        }
        let (width, height) = image::image_dimensions(path).expect("read image size");
        let (w, h) = (f64::from(width), f64::from(height));
        let reply = match mode.as_str() {
            "bad-json" => "this is not json".to_string(),
            "error-reply" => json!({"id": id, "error": "cannot read this image"}).to_string(),
            "wrong-id" => json!({"id": id + 1, "width": width, "height": height, "detections": []})
                .to_string(),
            "wrong-size" => {
                json!({"id": id, "width": width + 1, "height": height, "detections": []})
                    .to_string()
            }
            "missing-field" => json!({"id": id, "width": width, "height": height}).to_string(),
            "drop-small" if width < 200 => {
                json!({"id": id, "width": width, "height": height, "detections": []}).to_string()
            }
            _ => json!({"id": id, "width": width, "height": height, "detections": boxes(w, h)})
                .to_string(),
        };
        writeln!(out, "{reply}").expect("write");
        out.flush().expect("flush");
    }
}
