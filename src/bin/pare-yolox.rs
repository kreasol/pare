//! pare-yolox: runs a YOLOX ONNX model as an external detector for pare
//! (protocol 1, see the README section "Use your own detector").
//!
//! Usage: pare-yolox <model.onnx>
//!
//! It loads the model once, prints the ready line, then answers one
//! request per line. stdout carries JSON only; messages go to stderr.

use std::env;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::ExitCode;

use pare::detect::Detector;
use pare::external::{PROTOCOL, reply_json};
use serde_json::{Value, json};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("pare-yolox: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [model] = args.as_slice() else {
        return Err("usage: pare-yolox <model.onnx>".to_string());
    };
    let mut detector = Detector::new(Path::new(model))
        .map_err(|err| format!("could not load model {model}: {err}"))?;
    let name = Path::new(model)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    let stdout = io::stdout();
    let mut out = stdout.lock();
    let ready = json!({ "protocol": PROTOCOL, "ready": true, "name": format!("yolox {name}") });
    writeln!(out, "{ready}")
        .and_then(|_| out.flush())
        .map_err(|err| format!("could not write to stdout: {err}"))?;

    for line in io::stdin().lock().lines() {
        let line = line.map_err(|err| format!("could not read stdin: {err}"))?;
        let request: Value =
            serde_json::from_str(&line).map_err(|err| format!("bad request: {err}"))?;
        let id = request
            .get("id")
            .and_then(Value::as_u64)
            .ok_or("request has no \"id\"")?;
        let path = request
            .get("image")
            .and_then(Value::as_str)
            .ok_or("request has no \"image\"")?;
        // image::open does not apply EXIF rotation, as the protocol asks.
        let reply = match image::open(path) {
            Ok(img) => match detector.detect_image(&img) {
                Ok(found) => reply_json(id, img.width(), img.height(), &found),
                Err(err) => json!({ "id": id, "error": err.to_string() }).to_string(),
            },
            Err(err) => {
                json!({ "id": id, "error": format!("could not open image: {err}") }).to_string()
            }
        };
        writeln!(out, "{reply}")
            .and_then(|_| out.flush())
            .map_err(|err| format!("could not write to stdout: {err}"))?;
    }
    Ok(())
}
