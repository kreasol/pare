use std::env;
#[cfg(feature = "detect")]
use std::fs::File;
#[cfg(feature = "detect")]
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;

const USAGE: &str = "usage: pare <image> <width> <quality>
       pare sweep <folder> <widths> <qualities>
       pare detect <image> <model.onnx>
       pare tune <folder> <model.onnx> <widths> <qualities> <max_drop> [--per-image <file.csv>]";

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
        [command, folder, model, widths, qualities, max_drop] if command == "tune" => {
            run_tune(folder, model, widths, qualities, max_drop, None)
        }
        [
            command,
            folder,
            model,
            widths,
            qualities,
            max_drop,
            flag,
            per_image,
        ] if command == "tune" && flag == "--per-image" => {
            run_tune(folder, model, widths, qualities, max_drop, Some(per_image))
        }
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

#[cfg(feature = "detect")]
fn run_tune(
    folder: &str,
    model: &str,
    widths: &str,
    qualities: &str,
    max_drop: &str,
    per_image: Option<&str>,
) -> Result<(), String> {
    let widths: Vec<u32> = parse_list(widths, "width")?;
    let qualities: Vec<u8> = parse_list(qualities, "quality")?;
    let max_drop: f64 = max_drop
        .parse()
        .ok()
        .filter(|value| (0.0..=1.0).contains(value))
        .ok_or_else(|| format!("max_drop {max_drop:?} is not a number from 0 to 1\n{USAGE}"))?;

    // Create the per-image file first, so a bad path fails before the
    // slow part.
    let mut per_image_file = match per_image {
        Some(path) => Some((
            path,
            File::create(path).map_err(|err| format!("could not write {path}: {err}"))?,
        )),
        None => None,
    };

    let mut detector = pare::detect::Detector::new(Path::new(model))
        .map_err(|err| format!("could not load model {model}: {err}"))?;
    let tune =
        pare::tune::tune(Path::new(folder), &mut detector, &widths, &qualities).map_err(|err| {
            match err {
                pare::Error::Io(err) => format!("could not read folder {folder}: {err}"),
                err => err.to_string(),
            }
        })?;

    for skip in &tune.skipped {
        eprintln!("skip {}: {}", skip.file, skip.reason);
    }
    eprintln!(
        "images: {}, original total bytes: {}, reference objects: {}",
        tune.images, tune.original_bytes, tune.reference_objects
    );
    eprintln!(
        "self-check: original vs original f1 {:.3}",
        tune.self_check.f1()
    );
    println!("{}", pare::tune::TUNE_CSV_HEADER);
    for row in &tune.rows {
        println!("{}", row.to_csv());
    }
    if let Some((path, file)) = &mut per_image_file {
        let mut text = format!("{}\n", pare::tune::IMAGE_CSV_HEADER);
        for row in &tune.per_image {
            text.push_str(&row.to_csv());
            text.push('\n');
        }
        file.write_all(text.as_bytes())
            .map_err(|err| format!("could not write {path}: {err}"))?;
    }
    match pare::tune::choose(&tune.rows, max_drop) {
        Some(row) => eprintln!(
            "chosen: width {}, quality {}, total_bytes {}, f1 {:.4}, drop {:.4}",
            row.width,
            row.quality,
            row.total_bytes,
            row.score.f1(),
            row.score.f1_drop()
        ),
        None => {
            let best = tune
                .rows
                .iter()
                .max_by(|a, b| a.score.f1().total_cmp(&b.score.f1()));
            match best {
                Some(row) => eprintln!(
                    "chosen: none (no setting has drop <= {max_drop}; best f1 {:.4} at width {}, quality {})",
                    row.score.f1(),
                    row.width,
                    row.quality
                ),
                None => eprintln!("chosen: none (no settings)"),
            }
        }
    }
    Ok(())
}

#[cfg(not(feature = "detect"))]
fn run_tune(
    _folder: &str,
    _model: &str,
    _widths: &str,
    _qualities: &str,
    _max_drop: &str,
    _per_image: Option<&str>,
) -> Result<(), String> {
    run_detect("", "")
}
