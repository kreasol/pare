# Changelog

## 0.1.0 - unreleased

First release. The crate is `pare-image`; the commands are `pare` and
`pare-yolox`.

### Added

- `pare <image> <width> <quality>`: resize one image (Triangle filter,
  keeps the aspect ratio, never upscales), encode it as JPEG and print the
  size in bytes.
- `pare sweep <folder> <widths> <qualities>`: the same for every image,
  width and quality in a folder, as CSV with the encode time.
- `pare detect <image> --external <detector.json>`: run a box detector on
  one image and print its detections as CSV.
- `pare tune <folder> --external <detector.json> <widths> <qualities>
  <max_drop> [--per-image <file.csv>]`: find the cheapest width and
  quality whose detections stay within `max_drop` (1 - F1) of the
  detections on the originals; with a self-check that the detector is
  deterministic.
- External detectors: any program that speaks protocol 1 (JSON lines over
  stdin and stdout), started once per run, with timeouts and clear errors.
- `pare-yolox <model.onnx>` (feature `detect`, Linux only): runs a YOLOX
  ONNX model (official release 0.1.1rc0) as an external detector.
- Example adapter `examples/adapters/ssdlite_adapter.py` (torchvision
  SSDlite320-MobileNetV3-Large, local weights only).

### Known limitations

See "Limitations" in the README.
