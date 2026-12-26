use std::env;
use std::process::ExitCode;

const USAGE: &str = "usage: pare <image> <width> <quality>";

fn main() -> ExitCode {
    match run() {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<String, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [path, width, quality] = args.as_slice() else {
        return Err(USAGE.to_string());
    };

    let width: u32 = width
        .parse()
        .map_err(|_| format!("width {width:?} is not a whole number\n{USAGE}"))?;
    let quality: u8 = quality
        .parse()
        .map_err(|_| format!("quality {quality:?} is not a number in 1..=100\n{USAGE}"))?;

    let img = image::open(path).map_err(|err| format!("could not open {path}: {err}"))?;
    let out = pare::compress(&img, width, quality).map_err(|err| err.to_string())?;

    Ok(format!(
        "{path}: {}x{} -> {}x{}, JPEG quality {quality}, {} bytes",
        img.width(),
        img.height(),
        out.width,
        out.height,
        out.jpeg.len()
    ))
}
