#!/bin/sh
set -eu

project_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$project_dir"

case ${1:-simulator} in
    simulator)
        platform=iphonesimulator
        supported=iPhoneSimulator
        target=aarch64-apple-ios-sim
        profile=dev
        binary_profile=debug
        bundle_id=dev.cliphistory.rust
        app="$project_dir/DerivedData/Clip.rs-Simulator.app"
        ;;
    device)
        platform=iphoneos
        supported=iPhoneOS
        target=aarch64-apple-ios
        profile=release
        binary_profile=release
        bundle_id=${CLIP_HISTORY_BUNDLE_ID:-dev.cliphistory.app}
        app="$project_dir/DerivedData/Clip.rs.app"
        ;;
    *)
        echo "Usage: $0 [simulator|device]" >&2
        exit 2
        ;;
esac

SDKROOT="$(xcrun --sdk "$platform" --show-sdk-path)" \
    IPHONEOS_DEPLOYMENT_TARGET=17.0 \
    CARGO_TARGET_DIR="$project_dir/crates/target" \
    cargo build --manifest-path crates/Cargo.toml --package clip-history-app --locked --target "$target" --profile "$profile"

binaries="$project_dir/crates/target/$target/$binary_profile"
mkdir -p "$app/PlugIns/Keyboard.appex" "$app/PlugIns/SaveAction.appex"
rm -rf "$app/Settings.bundle"
cp "$binaries/clip-history-app" "$app/ClipHistoryRust"
cp "$binaries/keyboard" "$app/PlugIns/Keyboard.appex/keyboard"
cp "$binaries/share" "$app/PlugIns/SaveAction.appex/share"

icon_info=$(mktemp "$project_dir/DerivedData/cliphistory-icons.XXXXXX")
trap 'rm -f "$icon_info"' EXIT HUP INT TERM
xcrun actool resources/ios/AppIcon.icon resources/ios/Assets.xcassets \
    --compile "$app" --output-partial-info-plist "$icon_info" --app-icon AppIcon \
    --target-device iphone --minimum-deployment-target 17.0 --platform "$platform" \
    --bundle-identifier "$bundle_id" >&2

python3 - "$app" "$supported" "$bundle_id" "$icon_info" <<'PYTHON'
import os
import plistlib
import sys
from pathlib import Path

app, platform, bundle_id, icon_info = sys.argv[1:]
app = Path(app)
device = platform == "iPhoneOS"
group = "group." + bundle_id

for source, path, suffix, extension in (
    ("Info", app, "", ""),
    ("Keyboard", app / "PlugIns/Keyboard.appex", ".keyboard", "键盘"),
    ("SaveAction", app / "PlugIns/SaveAction.appex", ".save" if device else ".share", "分享"),
):
    info = plistlib.loads(Path("resources/ios", source + ".plist").read_bytes())
    info["CFBundleIdentifier"] = bundle_id + suffix
    info["CFBundleSupportedPlatforms"] = [platform]
    info["ClipHistoryAppGroup"] = group
    if device:
        # SideStore uses the display name when registering each extension App ID.
        # Apple's appIdName parameter rejects non-ASCII names in this flow.
        info["CFBundleDisplayName"] = "Save to Clip.rs" if extension == "分享" else "Clip.rs"
        info["CFBundleName"] = "Clip.rs"
    if not extension:
        info.update(plistlib.loads(Path(icon_info).read_bytes()))
        info["UISupportedInterfaceOrientations"] = ["UIInterfaceOrientationPortrait"]
    (path / "Info.plist").write_bytes(plistlib.dumps(info))

if device:
    shared = {"com.apple.security.application-groups": [group]}
    (app.parent / "Clip.rs-App.entitlements").write_bytes(plistlib.dumps(shared))
    (app.parent / "Clip.rs-Extensions.entitlements").write_bytes(plistlib.dumps(shared))
PYTHON

if [ "$platform" = iphonesimulator ]; then
    codesign --force --sign - --entitlements resources/ios/AppGroup.entitlements "$app/PlugIns/Keyboard.appex"
    codesign --force --sign - --entitlements resources/ios/AppGroup.entitlements "$app/PlugIns/SaveAction.appex"
    codesign --force --sign - --entitlements resources/ios/AppGroup.entitlements "$app"
else
    # SideStore discovers requested capabilities from the bundle's signature.
    # These ad-hoc signatures are replaced when SideStore provisions the app.
    codesign --force --sign - --entitlements "$app/../Clip.rs-Extensions.entitlements" "$app/PlugIns/Keyboard.appex"
    codesign --force --sign - --entitlements "$app/../Clip.rs-Extensions.entitlements" "$app/PlugIns/SaveAction.appex"
    codesign --force --sign - --entitlements "$app/../Clip.rs-App.entitlements" "$app"
fi
printf '%s\n' "$app"
