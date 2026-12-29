#!/bin/sh
# The same as build.ps1, for trying the update button on Linux: build.sh <folder>
set -e
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$1/target"
cargo build --locked --profile quick -p app --message-format=json-render-diagnostics
cp "$1/target/quick/form" "$1/Form.exe"
