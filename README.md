# Clip.rs

Clip.rs is an iPhone clipboard manager for text and images. Save the current clipboard from the app or keyboard, or save content directly from the iOS share sheet. The keyboard inserts saved text and copies saved images for pasting in the destination app.

## Project layout

- `crates/app/` contains the Native Shell app, UIKit controls, keyboard, and share extension.
- `crates/core/` manages SQLite storage, history, collections, and iCloud replica merging.
- `resources/` contains iOS packaging assets, entitlements, and design files.
- `docs/` contains the [architecture and verification guide](docs/architecture.md).

## Build and test

Use an Apple silicon Mac with Xcode 26 or later, Rust, and Python 3.

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo test --manifest-path crates/Cargo.toml --workspace --locked
./scripts/run-rust-ios.sh booted
```

The simulator script installs **Clip.rs** on the booted simulator. Pass a simulator UDID to select a specific device.

```sh
./scripts/prepare-rust-ios.sh device
```

The device build produces `DerivedData/Clip.rs.app` and its entitlement files. Sign the app and both extensions with the same Apple development team, provision their bundle IDs, and enable the same App Group for all three. Set `CLIP_HISTORY_BUNDLE_ID` and `CLIP_HISTORY_ICLOUD_CONTAINER` to use your own identifiers.

## Continuous integration

Pushes trigger the iOS release build on GitHub Actions. Download `Clip.rs.ipa` from the run's **Artifacts** section. The IPA contains the main app and both extensions. CI builds it without distribution signing, so installing it on an iPhone requires signing and provisioning.
