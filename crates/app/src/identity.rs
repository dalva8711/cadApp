//! The app's identity (ADR 0009). The bundle ID is the root of every derived identifier: the
//! settings folder, the Keychain service, the `.cad` UTI and the log subsystem.

/// The bundle ID. Must match the `Info.plist` that `scripts/bundle.sh` generates (task 2.36).
/// Never derive it from `NSBundle.mainBundle`, so `cargo run` and the bundled app share one
/// settings folder.
pub const BUNDLE_ID: &str = "io.github.dalva8711.cad";

/// The name shown in menus, the Dock and the About panel. Must match `app_name` in
/// `scripts/bundle.sh`.
pub const APP_NAME: &str = "cadApp";
