# Clip.rs

Clip.rs is an iPhone clipboard manager for text and images. Save the current clipboard from the app or keyboard, or save content directly from the iOS share sheet. The keyboard inserts saved text and copies saved images for pasting in the destination app.

## Project layout

- `crates/app/` contains the Native Shell app, UIKit controls, keyboard, and share extension.
- `crates/core/` manages SQLite storage, history, and collections.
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

The device build produces `DerivedData/Clip.rs.app` and its entitlement files. It applies ad-hoc signatures so sideloading tools can discover the requested App Group capability; these signatures cannot install the app on an iPhone by themselves. Set `CLIP_HISTORY_BUNDLE_ID` to use your own identifier. The app no longer requests iCloud capabilities.

If a sideloading signer strips the App Group entitlement, the main app stores history in its own container so it can still open. The keyboard and share extensions need the App Group entitlement to access that history.

For a device build with working extensions:

1. Configure three App IDs under an Apple development team: `<bundle-id>`, `<bundle-id>.keyboard`, and `<bundle-id>.save`. Assign `group.<bundle-id>` to all three. Free Personal Team profiles expire after seven days.
2. Generate separate development provisioning profiles for the three App IDs, including the device and signing certificate. Regenerate them whenever capabilities change.
3. Sign each extension with its matching profile and `DerivedData/Clip.rs-Extensions.entitlements`, then sign the containing app with its profile and `DerivedData/Clip.rs-App.entitlements`.
4. Verify the signed app and both extensions contain the same `com.apple.security.application-groups` value before installing via Device Hub. The iOS "Allow Full Access" keyboard switch is also required for keyboard capture, but it cannot grant a missing App Group entitlement.

For SideStore, package the device `.app` in an IPA and install it with both extensions retained and **separate profiles for extensions**. Do not choose "Use Main Profile": SideStore skips generating extension profiles in that mode. SideStore obtains and refreshes its own profiles; a profile generated separately by Xcode is not what SideStore renews. SideStore can change the App Group identifier while re-signing; Clip.rs reads the identifier from its final signature. After installing, verify that the main app and keyboard have the same nonempty App Group, then refresh the app in SideStore and check again. Refreshing an earlier installation made from an unsigned IPA does not add the missing capability by itself.

The app follows the iPhone's preferred language by default. Choose Chinese or English under **Settings → App language** to override it. The setting is shared with the keyboard and share extensions. Tapping **Paste from Other Apps** reads the current clipboard to request iOS paste access when it contains content copied in another app.

## Continuous integration

Pushes trigger the iOS build on GitHub Actions. Successful builds from the default branch also publish a new GitHub Release. The latest IPA always has the same URL: <https://github.com/jiengup/Clip.rs/releases/latest/download/Clip.rs.ipa>. Builds from other branches still appear in the run's **Artifacts** section but do not replace the latest release.

The IPA contains the main app and both extensions. CI builds it without distribution signing, so installing it on an iPhone requires signing and provisioning. In BariStore, retain both extensions and use separate profiles for them; do not enable **Use Main Profile**.
