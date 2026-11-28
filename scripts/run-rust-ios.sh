#!/bin/sh
set -eu

project_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
device=${1:-booted}
app=$("$project_dir/scripts/prepare-rust-ios.sh" simulator)
xcrun simctl install "$device" "$app"
xcrun simctl launch --terminate-running-process "$device" dev.cliphistory.rust
