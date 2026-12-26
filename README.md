<p align="center">
  <img src="assets/logo.png" alt="pare logo" width="160">
</p>

# pare

**PARE: Performance-Aware Resource Economizer**

pare is a Rust command-line tool and library. It measures how
compressing input images (smaller width, lower JPEG quality) changes what
an object detector finds, and finds the cheapest setting that keeps the
detector's results within a limit you set.

The crate is called `pare-image`; it installs the commands `pare` and,
with the `detect` feature, `pare-yolox`.

## Install

1. **From crates.io** (needs Rust 1.88 or newer):

   ```sh
   cargo install pare-image                     # pare only
   cargo install pare-image --features detect   # pare and pare-yolox (Linux only; Rust 1.92, C compiler)
   ```

2. **Prebuilt binaries:** download the archive for your platform from the
   GitHub release page (`https://github.com/kreasol/pare/releases`), unpack
   it, and put `pare` (and `pare-yolox`) on your `PATH`.

3. **From source:**

   ```sh
   git clone https://github.com/kreasol/pare
   cd pare
   cargo build --release                   # target/release/pare
   cargo build --release --features detect # also target/release/pare-yolox (Linux only)
   ```

## Supported platforms

| Platform | `pare` | `pare-yolox` (feature `detect`) |
|---|---|---|
| Linux x86_64 | yes | yes |
| Linux aarch64 | yes | yes |
| Windows x86_64 | yes | not supported yet |
| macOS aarch64 (Apple silicon) | yes | not supported yet |

The `detect` feature is not supported on Windows and macOS yet: the ONNX
Runtime version pare uses has no CPU-only prebuilt build there. On those
platforms, use `pare` with `--external` and an adapter (see "Use your own
detector"). Only Linux x86_64 is tested with real models; the other
platforms run the test suite in CI, including the external-detector tests
with a fake detector.

## Limitations

- **Box detectors only:** no masks, keypoints, tracking or
  classification-only models.
- **An adapter is needed** for any detector other than YOLOX: a small
  program that speaks pare's protocol (see "Use your own detector").
- **JPEG output only.**
- **The output can be bigger than the input.** Encoding an already
  compressed JPEG at a high quality can give a larger file (one test image
  grew to 170% at quality 90).
- **`sweep` and `tune` treat widths larger than the image differently:**
  `sweep` skips such a setting for that image, `tune` encodes the image at
  its own width.
- **Drop is measured against the detector's own output** on the original
  image, not against ground truth. A low drop means "the detector finds
  the same things", not "the detector is right".
- **With PNG input, savings are against the PNG file size,** which is
  usually much larger than a JPEG of the same image.

## Status

pare can resize one image and encode it as JPEG. It prints the size of
the result in bytes. It can also sweep a folder of images over many
widths and qualities, run an object detector on one image, and find the
cheapest compression setting that keeps the detector's results.

```sh
pare <image> <width> <quality>
```

- `width`: new width in pixels, from 1 to the original width. The height
  keeps the aspect ratio. pare does not upscale.
- `quality`: JPEG quality, from 1 to 100.
- Resize filter: `Triangle` (bilinear). The filter changes the result.
- Input formats: PNG and JPEG.

Example (real run, see the note on test images below):

```text
$ pare Felis_catus-cat_on_snow.jpg 640 75
Felis_catus-cat_on_snow.jpg: 3000x2000 -> 640x427, JPEG quality 75, 37802 bytes
```

### Sweep a folder

```sh
pare sweep <folder> <widths> <qualities>
```

Runs every width and quality on every image in the folder and prints CSV
to stdout. Widths and qualities are comma-separated lists.

```text
$ pare sweep images 640 90,50
file,original_width,original_height,original_bytes,width,height,quality,output_bytes,encode_ms
Felis_catus-cat_on_snow.jpg,3000,2000,2125399,640,427,50,26177,32.552
Felis_catus-cat_on_snow.jpg,3000,2000,2125399,640,427,90,65083,28.816
...
```

The times come from one run on an AMD Ryzen 5 6600H, release build. They
change from run to run.

- Rows are sorted by file name, then width, then quality, all ascending.
- `encode_ms` is the time of resize + encode in milliseconds. Reading and
  decoding the file is not included.
- Only files directly in the folder are used. Subfolders are ignored.
- A file that cannot be read, or a width larger than the image, is
  skipped. pare says why on stderr and goes on. The exit code is still 0.
- File names with a comma or a quote are quoted (RFC 4180).

Known limits:

- Alpha is dropped without blending.
- EXIF orientation is not applied.

### Detect objects with YOLOX (`pare-yolox`)

pare runs every detector through `--external` (see "Use your own
detector" below). For YOLOX, this package has a second program,
`pare-yolox`, that runs a YOLOX ONNX model and speaks that protocol.

```sh
pare detect <image> --external yolox.json
```

with `yolox.json`:

```json
{"command": ["pare-yolox", "yolox_nano.onnx"]}
```

It prints CSV: one line per object with class name, score and box (`x`,
`y`, `width`, `height`, left-top corner, in pixels of the original
image). Objects are sorted by score, highest first.

Use case today: list the COCO objects in a photo, for example to count
chairs or beds. Planned, not working yet: check what a detector still
finds after the image was compressed with pare.

`pare-yolox` is built only with the cargo feature `detect`:

```sh
cargo build --release --features detect     # builds pare and pare-yolox
cargo install --path . --features detect    # installs both
cargo install --path .                      # installs only pare
```

- This needs a C compiler. The first build downloads ONNX Runtime 1.31
  (about 10 MB, MIT license) from `cdn.pyke.io`. The `ort` crate checks
  its sha256 and caches it in `~/.cache/ort.pyke.io`. Tested only on
  Linux x86_64.
- `pare` itself never needs ONNX Runtime.
- **Finding `pare-yolox`:** a bare `"pare-yolox"` in `command` is looked
  up on `PATH` only (for example after `cargo install`). A copy next to
  the config file needs `"./pare-yolox"`. An absolute path also works.
- The old form `pare detect <image> <model.onnx>` now stops with: `pare
  runs models only through --external; for YOLOX use pare-yolox (see
  README)`.

Get a model from the official YOLOX release 0.1.1rc0 (Apache-2.0):

- `yolox_nano.onnx` (3.7 MB): https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_nano.onnx
- `yolox_tiny.onnx` (20 MB): https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_tiny.onnx

Use the 0.1.1rc0 files. The YOLOX README says the older 0.1.0 models
expect input normalized with mean and std, which pare does not do.

Example (real run with `yolox_nano.onnx`):

```text
$ pare detect 000000001993.jpg --external yolox.json
class,score,x,y,width,height
bed,0.888,258.2,192.6,359.9,223.0
chair,0.819,115.7,247.1,111.4,147.6
dining table,0.656,0.0,244.8,155.0,169.9
```

Smoke test on 12 COCO val2017 images (2 each for chair, couch, potted
plant, bed, toilet, tv). This is a check that detection works, not an
accuracy measurement. Matching: same class, IoU >= 0.5. Release build,
AMD Ryzen 5 6600H, CPU only.

| Model | 6 classes TP / FP / FN | All 80 classes TP / FP / FN | Time per image |
|---|---|---|---|
| `yolox_nano.onnx` | 10 / 11 / 10 | 27 / 18 / 43 | 68 ms |
| `yolox_tiny.onnx` | 15 / 6 / 5 | 34 / 13 / 36 | 113 ms |

These numbers were measured when YOLOX still ran inside `pare`; a check
on the same 12 images gave identical `tune` results through `pare-yolox`
(both models). Time per image is the whole `pare detect` process,
including loading the model. To repeat it, download each image from
`http://images.cocodataset.org/val2017/<file>` and run `pare detect` on
it with `--external`. The 12 files: 000000027620, 000000030213, 000000010707,
000000023899, 000000031735, 000000221502, 000000001993, 000000010092,
000000038070, 000000055002, 000000040757, 000000056288 (all `.jpg`,
licensed CC BY 2.0 or CC BY-SA 2.0).

How it works: the image is scaled to the model input (416x416 for Nano
and Tiny) and padded with gray, like the official YOLOX ONNX demo. A box
is kept if its score is at least 0.3, and overlapping boxes are removed
with non-maximum suppression at IoU 0.45.

Known limits:

- Only the 80 COCO classes.
- The thresholds 0.3 and 0.45 are fixed.
- CPU only.
- Scores can differ a little from the Python YOLOX demo, because the
  resize is not exactly the same as in OpenCV.
- EXIF orientation is not applied.
- pare does not write an image with the boxes.
- An image file named `detect` cannot be used with the single-image
  command: `pare detect 640 80` is read as the old detect form. Use
  `./detect`.

### Use your own detector

`pare detect` and `pare tune` can use any box detector that runs as a
separate program. Give pare a config file instead of a model:

```sh
pare detect <image> --external <detector.json>
pare tune <folder> --external <detector.json> <widths> <qualities> <max_drop> [--per-image <file.csv>]
```

This works in the default build (no `detect` feature, no ONNX Runtime).
The output is the same as with a YOLOX model.

**Config file** (`detector.json`):

```json
{
  "command": ["python3", "ssdlite_adapter.py", "--weights", "ssdlite.pth"],
  "startup_timeout_s": 120,
  "timeout_s": 30
}
```

- `command` (required): the program and its arguments, as a list. pare
  starts it directly, without a shell. An absolute path works too, for
  example the `python` of a virtual environment.
- The program runs with the folder of `detector.json` as its working
  directory, so relative paths in the arguments (like `ssdlite.pth`) are
  relative to that folder. A program path with a folder in it
  (`./adapter`, `bin/adapter`) is also relative to that folder; a bare
  name (`python3`) is looked up on `PATH`.
- `startup_timeout_s` (default 120): time to load the model and print the
  ready line. `timeout_s` (default 30): time for each image, the first one
  included; do any warm-up before you print the ready line.
- Other keys are an error.

**Protocol (version 1).** One JSON object per line, UTF-8. Your program
reads requests on stdin and writes replies on stdout. **stdout is for
JSON only; write all logs to stderr.** pare passes your stderr through
as it comes, mixed with its own messages.

**Flush stdout after every line.** Many languages buffer stdout when it
is a pipe (Python does: use `print(..., flush=True)`). Without a flush,
pare waits and then stops with "did not send the ready line within ... s"
or "did not answer image ... within ... s".

1. When the model is loaded, print a ready line:
   `{"protocol": 1, "ready": true, "name": "my-detector"}`. `protocol`
   (must be 1) and `ready` (must be `true`) are required; `name` is
   optional, and pare prints it as `detector: <name>`. Key order and
   spaces do not matter.
2. For each request `{"id": 7, "image": "/abs/path/file.jpg"}`, read the
   image file and print one reply with the same `id`. Ids start at 1 and
   count up. `image` is always an absolute path; requests have no other
   keys. Images can be grayscale or color JPEG or PNG; convert them to
   the format your model needs, but do not rotate them.

   ```json
   {"id": 7, "width": 640, "height": 480,
    "detections": [{"class": "chair", "score": 0.87, "x": 12.5, "y": 30.0, "width": 100.0, "height": 80.0}]}
   ```

   or, if this image cannot be handled: `{"id": 7, "error": "message"}`.
   An error reply **stops the whole run** (exit code 1); pare does not
   skip the image.
3. When pare closes stdin, exit. pare waits 5 s, then stops the program.
   Your exit code is not checked at that point.

Requests come one at a time; answer each before the next arrives.

- **Coordinates:** pixels of the image file exactly as stored (do **not**
  rotate by EXIF), origin at the top-left, x to the right, y down. `x`,
  `y` are the left and top edge; `width`, `height` the box size. The same
  as pare's CSV output.
- `width`, `height` in the reply: the size of the image you read. pare
  checks it against the file it sent.
- `class`: any name. `score`: a number from 0 to 1. All box values are
  numbers (whole numbers or decimals). Only left, top, width, height is
  accepted, not two corners.
- pare applies **no** score threshold and **no** NMS to your detections:
  send your final detections. Boxes outside the image are clipped.
- Extra keys in a reply are ignored.

pare starts the program **once** and sends all images to it, so the model
loads once. `tune` with N images and S settings sends N + N + N x S
requests: the originals (their detections are the reference), the
originals again (the self-check, which must give the same detections),
then every compressed version. Originals are sent by their own path;
each compressed version is written to a temporary folder (in the system
temp folder) and sent by that path.

**Errors** (pare stops with exit code 1 and stops the program): the
program cannot start, no ready line in time, bad JSON, a missing or wrong
field, a wrong `id`, a wrong image size, an `error` reply, no reply in
time, or the program exits.

**Example adapter:** `examples/adapters/ssdlite_adapter.py` in this
repository wraps torchvision's SSDlite320-MobileNetV3-Large. It needs
Python 3, `torch` and `torchvision`, and a local weights file
(`ssdlite320_mobilenet_v3_large_coco-a79551df.pth`, 14 MB, from
`https://download.pytorch.org/models/`; torchvision code BSD-3, weights
trained on COCO). It never downloads: `--weights` must be a local file.
`--weights`, `--score-threshold` (default 0.3) and `--threads` are
options of this script, not part of the protocol. If you write your own
torchvision adapter, build the model with `weights=None,
weights_backbone=None` and load your file; otherwise torchvision tries to
download weights.

**What "any detector" does not cover:**

- Only boxes: no masks, keypoints, tracking, video or classification-only
  models.
- Class names are compared as given; there is no mapping between class
  lists of different models.
- No batching and no parallel requests: one image at a time.
- The detector must read image files from disk. `tune` writes each
  compressed image to a temporary file, so disk time is part of the run.
- Paths that are not valid UTF-8 are not supported.
- `tune` needs a **deterministic** detector: the same file must give the
  same detections every time. pare checks this with a self-check on the
  originals and stops if it fails. With PyTorch on CPU, a fixed number of
  threads helps.
- Pressing Ctrl-C can leave the temporary folder (`pare-<number>-...` in
  the system temp folder) behind; delete it by hand.
- pare runs the command you give, with your user rights.

### Find the cheapest setting

```sh
pare tune <folder> --external <detector.json> <widths> <qualities> <max_drop>
```

Works with any detector through `--external`, for example `pare-yolox`
(see above). For every image in the folder,
pare first detects objects on the original: that is the reference. Then,
for every width and JPEG quality, it compresses each image, decodes the
JPEG, detects again and matches the result against the reference (same
class, IoU >= 0.5). It adds up TP, FP and FN over all images and
computes F1 and drop = 1 - F1. It picks the setting with the smallest
total bytes whose drop is at most `max_drop` (a number from 0 to 1).

- stdout: CSV, one row per setting:
  `width,quality,images_capped,total_bytes,tp,fp,fn,f1,drop`.
- stderr: skipped files, a self-check, and the chosen setting, or
  `chosen: none` if no setting is good enough.
- The detector is started once, so the model is loaded once.
- A width larger than an image is capped to the image width
  (`images_capped` counts this), so every setting uses the same images.
- Self-check: before the settings, pare detects on the originals a
  second time. This must give F1 = 1, or pare stops with an error.

Use case: decide how much to shrink camera images before sending them to
a detector, when you can accept a small change in what it finds.

Example (real run on the 12 COCO images of the smoke test above, with
`yolox_tiny.onnx` through `pare-yolox` (`yolox_tiny.json`:
`{"command": ["pare-yolox", "yolox_tiny.onnx"]}`), release build, AMD
Ryzen 5 6600H, about 13 s):

```text
$ pare tune images --external yolox_tiny.json 640,416,320,256,208,160,128 90,75,50,30,10 0.05
width,quality,images_capped,total_bytes,tp,fp,fn,f1,drop
128,10,0,17495,0,0,47,0.0000,1.0000
...
416,90,0,520470,43,3,4,0.9247,0.0753
640,10,3,170186,29,9,18,0.6824,0.3176
640,30,3,310775,43,8,4,0.8776,0.1224
640,50,3,424849,42,3,5,0.9130,0.0870
640,75,3,632393,45,4,2,0.9375,0.0625
640,90,3,1170804,45,2,2,0.9574,0.0426
(stderr)
detector: yolox yolox_tiny.onnx
images: 12, original total bytes: 1751111, reference objects: 47
self-check: original vs original f1 1.000
chosen: width 640, quality 90, total_bytes 1170804, f1 0.9574, drop 0.0426
```

With `max_drop` 0.10 the same run chooses width 640, quality 50:
424,849 bytes (24% of the original files), F1 0.913.

Add `--per-image <file.csv>` at the end to also write one row per image
and setting to a file. The normal output does not change.

```text
$ pare tune images --external yolox_tiny.json 640,416,320,256,208,160,128 90,75,50,30,10 0.05 --per-image per_image.csv
$ grep -E '^(image|000000001993.jpg,640,(50|90)),' per_image.csv
image,width,quality,bytes,tp,fp,fn
000000001993.jpg,640,50,33608,3,0,0
000000001993.jpg,640,90,103964,3,0,0
```

- Rows are sorted by image, then width, then quality.
- `width` is the width of the setting, also when the image was narrower
  and kept its own width.
- `tp + fn` is the number of reference objects in that image.
- The rows of one setting add up to that setting's row in the normal
  output.

Known limits:

- **Overfitting:** the setting is chosen and judged on the same images.
  It fits these images. Check it on other images that were not used for
  tuning before you trust it.
- The reference is the detector's own output on the originals, not the
  truth. F1 here means agreement with the original result, not accuracy.
- Objects with a score near 0.3 can appear or disappear after small
  changes. With few images this makes F1 jump.
- "Width" is the width, not the longest side, so portrait images are
  scaled less than landscape images.
- Only the `detect` build, CPU only.

Test images used in the examples:

- `Felis_catus-cat_on_snow.jpg`: Von.grzanka, Wikimedia Commons,
  CC BY-SA 3.0.
- `000000001993.jpg`: COCO 2017 val, Flickr photo 3223600591, CC BY 2.0.

## Build and check

```sh
cargo run
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo clippy --all-targets --features detect -- -D warnings
cargo test --features detect
```

## License

Apache-2.0. See [LICENSE](LICENSE). The release archives also contain
`THIRD-PARTY-LICENSES.txt` with the licenses of the Rust crates built into
the binaries and of ONNX Runtime (MIT, in `pare-yolox`).
