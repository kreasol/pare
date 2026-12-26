<p align="center">
  <img src="assets/logo.png" alt="pare logo" width="160">
</p>

# pare

**PARE: Performance-Aware Resource Economizer**

pare will be a Rust library and command-line tool. It will measure how
compressing input images changes a model's results.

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

### Detect objects

```sh
pare detect <image> <model.onnx>
```

Runs a YOLOX object detector on one image with ONNX Runtime and prints
CSV: one line per object with class name, score and box (`x`, `y`,
`width`, `height`, left-top corner, in pixels of the original image).
Objects are sorted by score, highest first.

Use case today: list the COCO objects in a photo, for example to count
chairs or beds. Planned, not working yet: check what a detector still
finds after the image was compressed with pare.

Detection is behind the cargo feature `detect`:

```sh
cargo build --release --features detect
```

- This needs a C compiler. The first build downloads ONNX Runtime 1.31
  (about 10 MB, MIT license) from `cdn.pyke.io`. The `ort` crate checks
  its sha256 and caches it in `~/.cache/ort.pyke.io`. Tested only on
  Linux x86_64.
- Without the feature nothing is downloaded, and `pare detect` says how
  to build it.

Get a model from the official YOLOX release 0.1.1rc0 (Apache-2.0):

- `yolox_nano.onnx` (3.7 MB): https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_nano.onnx
- `yolox_tiny.onnx` (20 MB): https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_tiny.onnx

Use the 0.1.1rc0 files. The YOLOX README says the older 0.1.0 models
expect input normalized with mean and std, which pare does not do.

Example (real run with `yolox_nano.onnx`):

```text
$ pare detect 000000001993.jpg yolox_nano.onnx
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

Time per image is the whole `pare detect` process, including loading
the model. To repeat it, download each image from
`http://images.cocodataset.org/val2017/<file>` and run `pare detect` on
it. The 12 files: 000000027620, 000000030213, 000000010707,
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
  command: `pare detect 640 80` is read as the detect command. Use
  `./detect`.

### Find the cheapest setting

```sh
pare tune <folder> <model.onnx> <widths> <qualities> <max_drop>
```

Needs the `detect` feature (see above). For every image in the folder,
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
- The model is loaded once.
- A width larger than an image is capped to the image width
  (`images_capped` counts this), so every setting uses the same images.
- Self-check: before the settings, pare detects on the originals a
  second time. This must give F1 = 1, or pare stops with an error.

Use case: decide how much to shrink camera images before sending them to
a detector, when you can accept a small change in what it finds.

Example (real run on the 12 COCO images of the smoke test above, with
`yolox_tiny.onnx`, release build, AMD Ryzen 5 6600H, about 12 s):

```text
$ pare tune images yolox_tiny.onnx 640,416,320,256,208,160,128 90,75,50,30,10 0.05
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
images: 12, original total bytes: 1751111, reference objects: 47
self-check: original vs original f1 1.000
chosen: width 640, quality 90, total_bytes 1170804, f1 0.9574, drop 0.0426
```

With `max_drop` 0.10 the same run chooses width 640, quality 50:
424,849 bytes (24% of the original files), F1 0.913.

Add `--per-image <file.csv>` at the end to also write one row per image
and setting to a file. The normal output does not change.

```text
$ pare tune images yolox_tiny.onnx 640,416,320,256,208,160,128 90,75,50,30,10 0.05 --per-image per_image.csv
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

Apache-2.0. See [LICENSE](LICENSE).
