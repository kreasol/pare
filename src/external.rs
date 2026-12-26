//! External detectors: a separate program that speaks protocol version 1,
//! JSON lines over stdin and stdout. See the README section "Use your own
//! detector".
//!
//! pare starts the program once, waits for its ready line, then sends one
//! request per image and reads one reply. The program's stderr is passed
//! through to pare's stderr (never piped), so a detector that logs a lot
//! cannot block.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::Error;
use crate::detect::{Detect, Detection, Frame, FrameFile};

/// The protocol version pare speaks.
pub const PROTOCOL: u64 = 1;
const DEFAULT_STARTUP_TIMEOUT_S: f64 = 120.0;
const DEFAULT_TIMEOUT_S: f64 = 30.0;
/// After pare closes stdin, the detector has this long to exit.
const EXIT_WAIT: Duration = Duration::from_secs(5);
const CONFIG_KEYS: [&str; 3] = ["command", "startup_timeout_s", "timeout_s"];

fn external(message: impl Into<String>) -> Error {
    Error::External(message.into())
}

/// A detector config file (`detector.json`).
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// The program to start, already resolved (see [`resolve_program`]).
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The folder of the config file: the detector's working directory.
    pub dir: PathBuf,
    pub startup_timeout: Duration,
    pub timeout: Duration,
}

impl Config {
    /// Reads and checks a config file.
    pub fn load(path: &Path) -> Result<Config, Error> {
        let text = fs::read_to_string(path)
            .map_err(|err| external(format!("could not read {}: {err}", path.display())))?;
        let parent = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let dir = std::path::absolute(parent).map_err(|err| {
            external(format!(
                "could not find the folder of {}: {err}",
                path.display()
            ))
        })?;
        Config::parse(&text, &dir)
    }

    /// Checks the JSON text of a config file whose folder is `dir`.
    pub fn parse(text: &str, dir: &Path) -> Result<Config, Error> {
        let value: Value = serde_json::from_str(text)
            .map_err(|err| external(format!("detector config is not valid JSON: {err}")))?;
        let object = value
            .as_object()
            .ok_or_else(|| external("detector config must be a JSON object"))?;
        for key in object.keys() {
            if !CONFIG_KEYS.contains(&key.as_str()) {
                return Err(external(format!("unknown key {key:?} in detector config")));
            }
        }
        let list = object
            .get("command")
            .and_then(Value::as_array)
            .ok_or_else(|| external("detector config needs \"command\": a list of strings"))?;
        let mut command = Vec::new();
        for item in list {
            let part = item
                .as_str()
                .ok_or_else(|| external("every item of \"command\" must be a string"))?;
            command.push(part.to_string());
        }
        if command.first().is_none_or(|program| program.is_empty()) {
            return Err(external("\"command\" must start with a program name"));
        }
        Ok(Config {
            program: resolve_program(&command[0], dir),
            args: command[1..].to_vec(),
            dir: dir.to_path_buf(),
            startup_timeout: seconds(object, "startup_timeout_s", DEFAULT_STARTUP_TIMEOUT_S)?,
            timeout: seconds(object, "timeout_s", DEFAULT_TIMEOUT_S)?,
        })
    }
}

fn seconds(object: &Map<String, Value>, key: &str, default: f64) -> Result<Duration, Error> {
    match object.get(key) {
        None => Ok(Duration::from_secs_f64(default)),
        Some(value) => value
            .as_f64()
            .filter(|s| s.is_finite() && *s > 0.0)
            .map(Duration::from_secs_f64)
            .ok_or_else(|| external(format!("{key:?} must be a number of seconds above 0"))),
    }
}

/// The program pare starts for `command[0]`.
///
/// A name with more than one path part (like `./adapter` or `bin/adapter`)
/// is joined to the config folder `dir`, so it means the same on every
/// operating system. An absolute path stays as it is. A bare name (like
/// `python3`) is left for the operating system to find on `PATH`.
pub fn resolve_program(program: &str, dir: &Path) -> PathBuf {
    let path = Path::new(program);
    if path.is_absolute() || path.components().count() == 1 {
        path.to_path_buf()
    } else {
        dir.join(path)
    }
}

/// Checks one reply line for request `id` and returns its detections.
///
/// `width` and `height` are the size of the image pare sent. Boxes are
/// clipped to the image and sorted by score, highest first. pare applies
/// no score threshold and no NMS.
pub fn parse_reply(line: &str, id: u64, width: u32, height: u32) -> Result<Vec<Detection>, Error> {
    let value: Value = serde_json::from_str(line).map_err(|_| {
        external(format!(
            "detector sent bad JSON for image {id}: {}",
            excerpt(line)
        ))
    })?;
    let object = value.as_object().ok_or_else(|| {
        external(format!(
            "detector reply for image {id} is not a JSON object"
        ))
    })?;
    let field = |name: &str| {
        external(format!(
            "detector reply for image {id}: missing or wrong {name:?}"
        ))
    };

    let got = object
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| field("id"))?;
    if got != id {
        return Err(external(format!(
            "detector reply has id {got}, expected {id}"
        )));
    }
    if let Some(message) = object.get("error") {
        let text = message.as_str().unwrap_or("(error is not a string)");
        return Err(external(format!(
            "detector could not handle image {id}: {text}"
        )));
    }
    let seen_width = object
        .get("width")
        .and_then(Value::as_u64)
        .ok_or_else(|| field("width"))?;
    let seen_height = object
        .get("height")
        .and_then(Value::as_u64)
        .ok_or_else(|| field("height"))?;
    if (seen_width, seen_height) != (u64::from(width), u64::from(height)) {
        return Err(external(format!(
            "detector saw {seen_width}x{seen_height}, expected {width}x{height} for image {id}"
        )));
    }
    let list = object
        .get("detections")
        .and_then(Value::as_array)
        .ok_or_else(|| field("detections"))?;

    let max_x = width as f32;
    let max_y = height as f32;
    let mut detections = Vec::new();
    for (i, item) in list.iter().enumerate() {
        let entry = |name: &str| field(&format!("detections[{i}].{name}"));
        let d = item.as_object().ok_or_else(|| entry("(object)"))?;
        let number = |name: &str| {
            d.get(name)
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .map(|v| v as f32)
                .ok_or_else(|| entry(name))
        };
        let class = d
            .get("class")
            .and_then(Value::as_str)
            .ok_or_else(|| entry("class"))?;
        let score = number("score")?;
        let (x, y, w, h) = (
            number("x")?,
            number("y")?,
            number("width")?,
            number("height")?,
        );
        let (x, w) = clip(x, w, max_x);
        let (y, h) = clip(y, h, max_y);
        detections.push(Detection {
            class: class.to_string(),
            score,
            x,
            y,
            width: w,
            height: h,
        });
    }
    detections.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(detections)
}

/// One reply line for request `id` (the format [`parse_reply`] reads).
///
/// Box values are written at full precision: an `f32` written here and read
/// back by `parse_reply` is exactly the same value.
pub fn reply_json(id: u64, width: u32, height: u32, detections: &[Detection]) -> String {
    let list: Vec<Value> = detections
        .iter()
        .map(|d| {
            json!({
                "class": d.class,
                "score": f64::from(d.score),
                "x": f64::from(d.x),
                "y": f64::from(d.y),
                "width": f64::from(d.width),
                "height": f64::from(d.height),
            })
        })
        .collect();
    json!({ "id": id, "width": width, "height": height, "detections": list }).to_string()
}

/// Clips the range start..start+size to 0..max. A range that is already
/// inside is returned unchanged, so its values keep every bit.
fn clip(start: f32, size: f32, max: f32) -> (f32, f32) {
    if start >= 0.0 && size >= 0.0 && start + size <= max {
        return (start, size);
    }
    let low = start.clamp(0.0, max);
    let high = (start + size).clamp(0.0, max);
    (low, (high - low).max(0.0))
}

fn excerpt(line: &str) -> String {
    line.chars().take(200).collect()
}

/// Why no line came from the detector.
enum NoLine {
    Timeout,
    Exited(String),
    Read(std::io::Error),
}

/// A running external detector.
pub struct ExternalDetector {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<std::io::Result<String>>,
    timeout: Duration,
    next_id: u64,
    temp: TempFolder,
    /// Set after any protocol failure: then the detector is killed at once
    /// instead of being given time to exit.
    broken: bool,
    /// The name from the ready line, if it sent one.
    pub name: Option<String>,
}

impl ExternalDetector {
    /// Starts the detector and waits for its ready line.
    pub fn start(config: &Config) -> Result<ExternalDetector, Error> {
        let mut child = Command::new(&config.program)
            .args(&config.args)
            .current_dir(&config.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| {
                external(format!(
                    "could not start detector {}: {err}",
                    config.program.display()
                ))
            })?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let (sender, lines) = mpsc::channel();
        if let Some(stdout) = stdout {
            thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        // From here on, the detector is owned by `detector`, so it is
        // killed and waited for on every error return (see Drop).
        let mut detector = ExternalDetector {
            child,
            stdin,
            lines,
            timeout: config.timeout,
            next_id: 1,
            temp: TempFolder::create()?,
            broken: false,
            name: None,
        };
        let seconds = config.startup_timeout.as_secs_f64();
        let line = detector
            .next_line(config.startup_timeout)
            .map_err(|why| match why {
                NoLine::Timeout => external(format!(
                    "detector did not send the ready line within {seconds} s"
                )),
                NoLine::Exited(status) => {
                    external(format!("detector exited ({status}) before the ready line"))
                }
                NoLine::Read(err) => external(format!("could not read from detector: {err}")),
            })?;
        detector.name = detector.check_ready(&line)?;
        Ok(detector)
    }

    fn check_ready(&mut self, line: &str) -> Result<Option<String>, Error> {
        let value: Value = serde_json::from_str(line).map_err(|_| {
            self.broken = true;
            external(format!(
                "detector sent bad JSON instead of the ready line: {}",
                excerpt(line)
            ))
        })?;
        let protocol = value.get("protocol").and_then(Value::as_u64);
        let ready = value.get("ready").and_then(Value::as_bool);
        if protocol != Some(PROTOCOL) || ready != Some(true) {
            self.broken = true;
            return Err(external(format!(
                "detector ready line must have \"protocol\": {PROTOCOL} and \"ready\": true, got: {}",
                excerpt(line)
            )));
        }
        Ok(value
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string))
    }

    fn next_line(&mut self, timeout: Duration) -> Result<String, NoLine> {
        match self.lines.recv_timeout(timeout) {
            Ok(Ok(line)) => Ok(line),
            Ok(Err(err)) => {
                self.broken = true;
                Err(NoLine::Read(err))
            }
            Err(RecvTimeoutError::Timeout) => {
                self.broken = true;
                Err(NoLine::Timeout)
            }
            Err(RecvTimeoutError::Disconnected) => Err(NoLine::Exited(self.exit_status())),
        }
    }

    /// The exit status after stdout closed. Waits up to 1 s for it.
    fn exit_status(&mut self) -> String {
        let start = Instant::now();
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.to_string(),
                Ok(None) if start.elapsed() < Duration::from_secs(1) => {
                    thread::sleep(Duration::from_millis(20))
                }
                Ok(None) => return "still running, stdout closed".to_string(),
                Err(err) => return format!("status unknown: {err}"),
            }
        }
    }

    fn send(&mut self, id: u64, image: &str) -> Result<(), Error> {
        let request = json!({ "id": id, "image": image }).to_string();
        let written = match self.stdin.as_mut() {
            Some(stdin) => writeln!(stdin, "{request}").and_then(|_| stdin.flush()),
            None => Err(std::io::Error::other("stdin is closed")),
        };
        written.map_err(|_| {
            let status = self.exit_status();
            external(format!(
                "detector exited ({status}) while handling image {id}"
            ))
        })
    }
}

impl Detect for ExternalDetector {
    fn detect(&mut self, frame: &Frame) -> Result<Vec<Detection>, Error> {
        let id = self.next_id;
        self.next_id += 1;
        let (path, temporary) = match frame.file {
            FrameFile::Path(path) => (
                std::path::absolute(path)
                    .map_err(|err| external(format!("could not find {}: {err}", path.display())))?,
                false,
            ),
            FrameFile::Jpeg(bytes) => {
                let path = self.temp.path.join(format!("{id}.jpg"));
                fs::write(&path, bytes).map_err(|err| {
                    external(format!("could not write {}: {err}", path.display()))
                })?;
                (path, true)
            }
        };
        let image = path
            .to_str()
            .ok_or_else(|| external(format!("path is not valid UTF-8: {}", path.display())))?
            .to_string();

        self.send(id, &image)?;
        let seconds = self.timeout.as_secs_f64();
        let line = self.next_line(self.timeout).map_err(|why| match why {
            NoLine::Timeout => external(format!(
                "detector did not answer image {id} within {seconds} s"
            )),
            NoLine::Exited(status) => external(format!(
                "detector exited ({status}) while handling image {id}"
            )),
            NoLine::Read(err) => external(format!("could not read from detector: {err}")),
        })?;
        if temporary {
            fs::remove_file(&path)
                .map_err(|err| external(format!("could not remove {}: {err}", path.display())))?;
        }
        parse_reply(&line, id, frame.image.width(), frame.image.height())
            .inspect_err(|_| self.broken = true)
    }
}

impl Drop for ExternalDetector {
    /// Closes stdin (the detector should then exit), waits up to 5 s, then
    /// kills it. After a protocol failure it is killed at once. Errors are
    /// not returned here because a drop cannot return them; the process is
    /// always waited for, so it never stays as a zombie.
    fn drop(&mut self) {
        drop(self.stdin.take());
        let start = Instant::now();
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if !self.broken && start.elapsed() < EXIT_WAIT => {
                    thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    // kill only fails if the process has already exited;
                    // wait in both cases so it does not stay as a zombie.
                    let _killed = self.child.kill();
                    let _status = self.child.wait();
                    return;
                }
            }
        }
    }
}

/// A folder for the compressed images of one run, removed when dropped.
struct TempFolder {
    path: PathBuf,
}

impl TempFolder {
    fn create() -> Result<TempFolder, Error> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("pare-{}-{nanos}", process::id()));
        fs::create_dir(&path)
            .map_err(|err| external(format!("could not create {}: {err}", path.display())))?;
        Ok(TempFolder { path })
    }
}

impl Drop for TempFolder {
    /// Removes the folder. A drop cannot return an error; the folder is in
    /// the system temp folder, so a leftover does no harm.
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.path);
    }
}
