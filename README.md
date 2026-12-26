<p align="center">
  <img src="assets/logo.png" alt="pare logo" width="160">
</p>

# pare

pare will be a Rust library and command-line tool. It will measure how
compressing input images changes a model's results.

## Status

pare can resize one image and encode it as JPEG. It prints the size of
the result in bytes.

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
