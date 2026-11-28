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
        app="$project_dir/DerivedData/ClipHistoryRust.app"
        ;;
    device)
        platform=iphoneos
        supported=iPhoneOS
        target=aarch64-apple-ios
        profile=release
        binary_profile=release
        bundle_id=${CLIP_HISTORY_BUNDLE_ID:-dev.cliphistory.app}
        app="$project_dir/DerivedData/ClipHistoryDevice.app"
        ;;
    *)
        echo "Usage: $0 [simulator|device]" >&2
        exit 2
        ;;
esac

SDKROOT="$(xcrun --sdk "$platform" --show-sdk-path)" \
    IPHONEOS_DEPLOYMENT_TARGET=17.0 \
    CARGO_TARGET_DIR="$project_dir/RustApp/target" \
    cargo build --manifest-path RustApp/Cargo.toml --locked --target "$target" --profile "$profile"

binaries="$project_dir/RustApp/target/$target/$binary_profile"
mkdir -p "$app/PlugIns/Keyboard.appex" "$app/PlugIns/SaveAction.appex"
cp "$binaries/clip-history-app" "$app/ClipHistoryRust"
cp "$binaries/keyboard" "$app/PlugIns/Keyboard.appex/keyboard"
cp "$binaries/share" "$app/PlugIns/SaveAction.appex/share"
cp -R Apple/App/Settings.bundle "$app/"
rm -rf "$app/nsh"

icon_info=$(mktemp "$project_dir/DerivedData/cliphistory-icons.XXXXXX")
trap 'rm -f "$icon_info"' EXIT HUP INT TERM
xcrun actool Apple/App/AppIcon.icon Apple/App/Assets.xcassets \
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
container = os.environ.get("CLIP_HISTORY_ICLOUD_CONTAINER", "iCloud." + bundle_id) if device else None

for source, path, suffix, extension in (
    ("Info", app, "", ""),
    ("Keyboard", app / "PlugIns/Keyboard.appex", ".keyboard", "键盘"),
    ("SaveAction", app / "PlugIns/SaveAction.appex", ".save" if device else ".share", "分享"),
):
    info = plistlib.loads(Path("RustApp", source + ".plist").read_bytes())
    info["CFBundleIdentifier"] = bundle_id + suffix
    info["CFBundleSupportedPlatforms"] = [platform]
    info["ClipHistoryAppGroup"] = group
    if device:
        info["CFBundleDisplayName"] = "存到 Clip History" if extension == "分享" else "Clip History"
        info["CFBundleName"] = "Clip History"
    if not extension:
        info.update(plistlib.loads(Path(icon_info).read_bytes()))
        info["UISupportedInterfaceOrientations"] = ["UIInterfaceOrientationPortrait"]
        if container:
            info["ClipHistoryCloudContainer"] = container
            info["NSUbiquitousContainers"] = {container: {
                "NSUbiquitousContainerIsDocumentScopePublic": True,
                "NSUbiquitousContainerName": "Clip History",
                "NSUbiquitousContainerSupportedFolderLevels": "None",
            }}
            info["UTExportedTypeDeclarations"] = [{
                "UTTypeIdentifier": bundle_id + ".replica",
                "UTTypeDescription": "Clip History iCloud Replica",
                "UTTypeConformsTo": ["public.data"],
                "UTTypeTagSpecification": {"public.filename-extension": ["cliphistory"]},
            }]
    (path / "Info.plist").write_bytes(plistlib.dumps(info))

if device:
    shared = {"com.apple.security.application-groups": [group]}
    cloud = {
        "com.apple.developer.icloud-container-identifiers": [container],
        "com.apple.developer.ubiquity-container-identifiers": [container],
        "com.apple.developer.icloud-services": ["CloudDocuments"],
    }
    (app.parent / "ClipHistoryDevice-App.entitlements").write_bytes(plistlib.dumps({**shared, **cloud}))
    (app.parent / "ClipHistoryDevice-Extensions.entitlements").write_bytes(plistlib.dumps(shared))
PYTHON

if [ "$platform" = iphonesimulator ]; then
    codesign --force --sign - --entitlements RustApp/AppGroup.entitlements "$app/PlugIns/Keyboard.appex"
    codesign --force --sign - --entitlements RustApp/AppGroup.entitlements "$app/PlugIns/SaveAction.appex"
    codesign --force --sign - --entitlements RustApp/AppGroup.entitlements "$app"
fi
printf '%s\n' "$app"
