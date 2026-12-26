#!/usr/bin/env bash
# Writes THIRD-PARTY-LICENSES.txt for the release archives:
# the licenses of all Rust crates in Cargo.lock (with the "detect"
# feature), from cargo-about, then ONNX Runtime's license and third-party
# notices (ONNX Runtime 1.31 is linked into pare-yolox).
# Needs cargo-about (cargo install cargo-about --locked --features cli).
set -euo pipefail
cd "$(dirname "$0")/.."
{
    cargo about generate --features detect about.hbs
    echo "================================================================================"
    echo "ONNX Runtime 1.31 (linked into pare-yolox)"
    echo "https://github.com/microsoft/onnxruntime"
    echo "================================================================================"
    echo
    cat licenses/onnxruntime-LICENSE.txt
    echo
    echo "--- ONNX Runtime third-party notices ---"
    echo
    cat licenses/onnxruntime-ThirdPartyNotices.txt
} > THIRD-PARTY-LICENSES.txt
echo "wrote THIRD-PARTY-LICENSES.txt"
