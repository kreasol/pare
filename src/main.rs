use std::env;
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;

const USAGE: &str = "usage: pare <image> <width> <quality>
       pare sweep <folder> <widths> <qualities>
       pare detect <image> <model.onnx>";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [command, folder, widths, qualities] if command == "sweep" => {
            run_sweep(folder, widths, qualities)
        }
        [command, image, model] if command == "detect" => run_detect(image, model),
        [path, width, quality] => run_single(path, width, quality),
        _ => Err(USAGE.to_string()),
    }
}

fn run_single(path: &str, width: &str, quality: &str) -> Result<(), String> {
    let width: u32 = width
        .parse()
        .map_err(|_| format!("width {width:?} is not a whole number\n{USAGE}"))?;
    let quality: u8 = quality
        .parse()
        .map_err(|_| format!("quality {quality:?} is not a number in 1..=100\n{USAGE}"))?;

    let img = image::open(path).map_err(|err| format!("could not open {path}: {err}"))?;
    let out = pare::compress(&img, width, quality).map_err(|err| err.to_string())?;

    println!(
        "{path}: {}x{} -> {}x{}, JPEG quality {quality}, {} bytes",
        img.width(),
        img.height(),
        out.width,
        out.height,
        out.jpeg.len()
    );
    Ok(())
}

fn run_sweep(folder: &str, widths: &str, qualities: &str) -> Result<(), String> {
    let widths: Vec<u32> = parse_list(widths, "width")?;
    let qualities: Vec<u8> = parse_list(qualities, "quality")?;

    let sweep = pare::sweep(Path::new(folder), &widths, &qualities).map_err(|err| match err {
        pare::Error::Io(err) => format!("could not read folder {folder}: {err}"),
        err => err.to_string(),
    })?;

    for skip in &sweep.skipped {
        eprintln!("skip {}: {}", skip.file, skip.reason);
    }
    println!("{}", pare::CSV_HEADER);
    for row in &sweep.rows {
        println!("{}", row.to_csv());
    }
    Ok(())
}

/// Parses a comma-separated list like "1280,640,320".
fn parse_list<T: FromStr>(text: &str, name: &str) -> Result<Vec<T>, String> {
    text.split(',')
        .map(|item| {
            item.parse()
                .map_err(|_| format!("{name} {item:?} in {text:?} is not a valid number\n{USAGE}"))
        })
        .collect()
}

#[cfg(feature = "detect")]
fn run_detect(image: &str, model: &str) -> Result<(), String> {
    let img = image::open(image).map_err(|err| format!("could not open {image}: {err}"))?;
    let mut detector = pare::detect::Detector::new(Path::new(model))
        .map_err(|err| format!("could not load model {model}: {err}"))?;
    let detections = detector.detect(&img).map_err(|err| err.to_string())?;

    println!("{}", pare::detect::DETECTION_CSV_HEADER);
    for detection in &detections {
        println!("{}", detection.to_csv());
    }
    Ok(())
}

#[cfg(not(feature = "detect"))]
fn run_detect(_image: &str, _model: &str) -> Result<(), String> {
    Err("this pare was built without the \"detect\" feature; \
         build it with: cargo build --release --features detect"
        .to_string())
}
