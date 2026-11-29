# Architecture and verification

The Cargo workspace contains two packages. The iOS app package builds three executables and owns the UIKit integration. The core package implements storage independently of UIKit so its transactions and migrations can be tested on the Mac.

The app and its keyboard and share extensions share a SQLite database through an App Group. Native Shell mounts Rust pages in the main app. History and collections load by cursor, and image thumbnails are fetched on demand.

iOS exposes the current clipboard. Clipboard capture runs when the keyboard appears, while the main app is active if enabled, or when the user explicitly imports or shares content. If several copies replace each other before the app can read the clipboard, earlier values cannot be recovered.

Optional iCloud Drive synchronization uses iCloud Documents. Each participating device writes a replica and merges remote history, collections, images, and deletions. Enable iCloud Documents and associate the configured container with the main app's bundle ID before signing.

## Verification

1. Import text twice and confirm the second import does not duplicate the latest matching entry.
2. Add the keyboard in iOS Settings and enable Full Access. With the main app closed, open the keyboard in another app and insert a saved text entry. Copy a saved image and use the destination app's Paste action.
3. Save text and an image through the share sheet and confirm both appear in history.
4. On two signed devices using the same Apple Account, verify iCloud uploads, downloads, and propagation of edits and deletions.
