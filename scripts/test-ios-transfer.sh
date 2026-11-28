#!/bin/sh
set -eu
cd "$(dirname -- "$0")/.."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sdk=$(xcrun --sdk iphonesimulator --show-sdk-path)
xcrun swiftc -target arm64-apple-ios17.0-simulator -sdk "$sdk" \
    -module-cache-path "$work/modules" -import-objc-header Apple/Shared/ClipCore.h \
    Apple/Shared/CaptureBatch.swift Apple/Shared/ClipboardTransfer.swift Apple/Shared/ClipboardStore.swift \
    Apple/Shared/RelativeImportTime.swift tests/ClipboardTransferProbe.swift \
    -L Apple/Generated/rust/iphonesimulator -lclip_history_core -lsqlite3 -o "$work/probe"
xcrun simctl spawn "${1:-booted}" "$work/probe"
