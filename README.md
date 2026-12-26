<p align="center">
  <img src="assets/logo.png" alt="pare logo" width="160">
</p>

# pare

pare will be a Rust library and command-line tool. It will measure how
compressing input images changes a model's results.

## Status

pare can resize one image and encode it as JPEG. It prints the size of
the result in bytes. It can also sweep a folder of images over many
widths and qualities.

```sh
pare <image> <width> <quality>
```

- `width`: new width in pixels, from 1 to the original width. The height
  keeps the aspect ratio. pare does not upscale.
- `quality`: JPEG quality, from 1 to 100.
- Resize filter: `Triangle` (bilinear). The filter changes the result.
- Input formats: PNG and JPEG.

Example:

```text
$ pare photo.png 640 80
photo.png: 1920x1080 -> 640x360, JPEG quality 80, 23456 bytes
```

### Sweep a folder

```sh
pare sweep <folder> <widths> <qualities>
```

Runs every width and quality on every image in the folder and prints CSV
to stdout. Widths and qualities are comma-separated lists.

```text
$ pare sweep images 1280,640 90,50
file,original_width,original_height,original_bytes,width,height,quality,output_bytes,encode_ms
photo.png,1920,1080,2345678,640,360,50,12345,4.210
photo.png,1920,1080,2345678,640,360,90,34567,4.388
...
```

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

## Build and check

```sh
cargo run
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

Apache-2.0. See [LICENSE](LICENSE).
