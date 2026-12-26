"""Example external detector for pare: torchvision SSDlite320-MobileNetV3-Large.

Speaks pare's protocol 1 (JSON lines): prints a ready line, then for each
request {"id", "image"} prints {"id", "width", "height", "detections"}.
stdout carries JSON only; all messages go to stderr.

Needs Python 3, torch and torchvision. --weights is a local file; this
script never downloads anything. The COCO weights are
ssdlite320_mobilenet_v3_large_coco-a79551df.pth from
https://download.pytorch.org/models/ (torchvision code: BSD-3; the weights
were trained on COCO).

detector.json:
    {"command": ["python3", "ssdlite_adapter.py",
                 "--weights", "ssdlite320_mobilenet_v3_large_coco-a79551df.pth"]}
"""

import argparse
import json
import os
import sys

import torch
from PIL import Image
from torchvision.models.detection import (
    SSDLite320_MobileNet_V3_Large_Weights,
    ssdlite320_mobilenet_v3_large,
)
from torchvision.transforms.functional import to_tensor


def log(message):
    print(f"ssdlite_adapter: {message}", file=sys.stderr, flush=True)


def reply(message):
    print(json.dumps(message), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--weights", required=True, help="local .pth file (never downloaded)")
    parser.add_argument("--score-threshold", type=float, default=0.3)
    parser.add_argument("--threads", type=int, default=4)
    args = parser.parse_args()

    if not os.path.isfile(args.weights):
        log(f"weights file not found: {args.weights}")
        sys.exit(1)
    torch.set_num_threads(args.threads)
    # No pretrained weights here: the model is built empty, then the local
    # file is loaded. This never downloads.
    model = ssdlite320_mobilenet_v3_large(weights=None, weights_backbone=None, num_classes=91)
    model.load_state_dict(torch.load(args.weights, map_location="cpu", weights_only=True))
    model.eval()
    # The class names are part of torchvision; reading them downloads nothing.
    categories = SSDLite320_MobileNet_V3_Large_Weights.COCO_V1.meta["categories"]

    reply({"protocol": 1, "ready": True, "name": "ssdlite320_mobilenet_v3_large"})
    log("ready")

    for line in sys.stdin:
        request = json.loads(line)
        request_id = request["id"]
        try:
            # No EXIF rotation: boxes must be in pixels of the file as stored.
            img = Image.open(request["image"]).convert("RGB")
        except OSError as err:
            reply({"id": request_id, "error": f"could not read image: {err}"})
            continue
        with torch.no_grad():
            out = model([to_tensor(img)])[0]
        detections = []
        for (x1, y1, x2, y2), score, label in zip(
            out["boxes"].tolist(), out["scores"].tolist(), out["labels"].tolist()
        ):
            if score < args.score_threshold:
                continue
            detections.append(
                {
                    "class": categories[label],
                    "score": round(score, 6),
                    "x": x1,
                    "y": y1,
                    "width": x2 - x1,
                    "height": y2 - y1,
                }
            )
        reply({"id": request_id, "width": img.width, "height": img.height, "detections": detections})


if __name__ == "__main__":
    main()
