#!/bin/sh
set -eu

project_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$project_dir"

framework=${NATIVE_SHELL_XCFRAMEWORK:-}
if [ -z "$framework" ] && command -v brew >/dev/null 2>&1; then
    framework="$(brew --prefix nsh)/libexec/embed/ios/NativeShell.xcframework"
fi
if [ ! -d "$framework" ]; then
    echo "Set NATIVE_SHELL_XCFRAMEWORK to the matching NativeShell.xcframework path." >&2
    exit 1
fi
framework=$(CDPATH= cd -- "$framework" && pwd)

generated="$project_dir/Apple/Generated"
mkdir -p "$generated"
ln -sfn "$framework" "$generated/NativeShell.xcframework"
nsh build UI/App.tsx --release --out "$generated/nsh"

build_core() {
    sdk=$1
    target=$2
    SDKROOT="$(xcrun --sdk "$sdk" --show-sdk-path)" \
        IPHONEOS_DEPLOYMENT_TARGET=17.0 \
        cargo build --manifest-path rust/Cargo.toml --locked --release --target "$target"
    mkdir -p "$generated/rust/$sdk"
    cp "rust/target/$target/release/libclip_history_core.a" "$generated/rust/$sdk/"
}

case ${1:-simulator} in
    simulator) build_core iphonesimulator aarch64-apple-ios-sim ;;
    device) build_core iphoneos aarch64-apple-ios ;;
    all)
        build_core iphonesimulator aarch64-apple-ios-sim
        build_core iphoneos aarch64-apple-ios
        ;;
    *)
        echo "Usage: $0 [simulator|device|all]" >&2
        exit 2
        ;;
esac
