# 0009: App identity and settings storage

- **Status:** Accepted (2026-12-14)
- **Date:** 2026-12-14
- **Phase:** 2 (task 2.4)
- **Inputs:** [phase-2-arch-input.md](../phase-plans/phase-2-arch-input.md) §2.3, [phase-2.md](../phase-plans/phase-2.md) tasks 2.33, 2.34, 2.36; user answers to questions 2–4 (one fixed accent, millimeters only, keep "cadApp" and a placeholder icon); [ADR 0005](0005-project-file-format.md) (versioning and unknown-key rules); PLAN.md Phase 8 (API key in the Keychain)
- **Verified against the pinned sources:** `objc2-foundation` 0.3.2 has `NSFileManager::URLsForDirectory_inDomains` (features `NSArray`, `NSPathUtilities`, `NSURL`), `NSSearchPathDirectory::ApplicationSupportDirectory` and `NSSearchPathDomainMask::UserDomainMask`. It's already linked with default features (all features) through `gpui-base` and `objc2-app-kit` (`cargo tree -i objc2-foundation@0.3.2`), so no new crate enters the build.

## Context
Phase 2 adds a Settings window (theme override) and remembers panel layout and the window frame. Several things hang off the app's identity and must not move later:
- the settings folder in Application Support
- the Keychain service name for the Claude API key (Phase 8)
- the Uniform Type Identifier for `.cad` files and the document icon (Phase 7)
- a Quick Look extension and the `os_log` subsystem (later)

**Changing the bundle ID after a release orphans all of these**: users lose settings and stored keys, and Finder associations break. The product name, by contrast, is still a placeholder ("cadApp", user answer 4) and will be decided before packaging (Phase 10). So the ID must not contain the product name.

Settings must also follow the engineering rules: nothing reachable from input may panic (a damaged file is input), no secrets in plain text, and cold start stays under budget (a small, bounded, synchronous read).

## Options considered
**Bundle ID**
1. **Product-name ID** (`com.cadapp.cadapp`, `io.github.<owner>.cadApp`): obvious, but it embeds a placeholder name and, for `com.cadapp`, implies owning a domain we don't own.
2. **Reverse-DNS under a namespace the project controls, with a generic leaf (chosen).** The repository lives at `github.com/dalva8711/cadApp`, and `dalva8711.github.io` is a namespace that account controls (the same convention Flathub uses for GitHub-hosted apps). The leaf `cad` names the category, not the product.
3. **A random or opaque ID** (`io.github.dalva8711.x7f3`): neutral, but unreadable in Finder, Console and Keychain Access, which hurts support. Rejected.

**Settings storage**
1. **`NSUserDefaults`**: native, but opaque to tests, awkward to point at a temp location, macOS-only, and untyped.
2. **A JSON file in Application Support (chosen)**: inspectable, diffable in tests through an env override, portable to the later Windows and Linux ports, and settable by a future AI tool through the same typed struct.
3. **TOML**: friendlier by hand, but adds a crate. `serde` and `serde_json` are already in `Cargo.lock` through GPUI, so JSON adds no new crate (task 2.33 adds them to `[workspace.dependencies]`, where they aren't yet).

## Decision

### Bundle ID: **`io.github.dalva8711.cad`**
- Written once as `pub const BUNDLE_ID: &str` in `cad-app` (`identity` module) and in the `Info.plist` that `scripts/bundle.sh` generates (task 2.36). `scripts/test-bundle.sh` asserts the two match.
- The code uses the constant, never `NSBundle.mainBundle.bundleIdentifier`, so unbundled `cargo run` and the bundled app share one settings folder.
- The display name (`CFBundleName`, `CFBundleDisplayName`, the menu bar, About) is "cadApp" for now and can change freely; nothing keys off it.
- The ID stays even if the repository moves to an organization or a custom domain; it's an identifier, not a URL that has to resolve.

**Derived identifiers, reserved now:**
| Use | Identifier | Owner |
|---|---|---|
| Settings folder | `~/Library/Application Support/io.github.dalva8711.cad/` | Phase 2 |
| Caches folder | `~/Library/Caches/io.github.dalva8711.cad/` | when needed |
| Keychain service for the Claude API key | `io.github.dalva8711.cad.claude-api` (generic password; the account name is Phase 8's choice) | Phase 8 |
| UTI for `.cad` project files | `io.github.dalva8711.cad.project` (conforms to `public.zip-archive`, `public.data`) | Phase 7 |
| Quick Look extension | `io.github.dalva8711.cad.quicklook` | later |
| `os_log` subsystem | `io.github.dalva8711.cad` | when logging is added |

### Settings file
- **Path:** `<Application Support>/io.github.dalva8711.cad/settings.json`. Application Support is resolved with `NSFileManager::defaultManager().URLsForDirectory_inDomains(ApplicationSupportDirectory, UserDomainMask)`, falling back to `$HOME/Library/Application Support`. The folder is created on first write with mode `0700`.
- **Test override:** if `CADAPP_CONFIG_DIR` is set to an absolute path, it replaces the whole folder (`$CADAPP_CONFIG_DIR/settings.json`). A relative or empty value is ignored with a log line. SELFTEST, CI and unit tests always set it to a temp folder; they never touch the real one.
- **Format:** pretty-printed UTF-8 JSON, keys in a stable order.
- **Contents (Phase 2):**
  ```text
  Settings {
      schema_version: u32,              // 1 in Phase 2
      theme: System | Light | Dark,     // default System
      units: Millimeters,               // the only variant (user answer 3); shown read-only
      panels: { sidebar_visible, sidebar_width, inspector_visible, inspector_width, timeline_visible },
      window_frame: Option<{ x, y, width, height }>,   // points; clamped to a visible screen on restore
      extra: Map<String, Value>,        // #[serde(flatten)]: unknown keys, preserved on write
  }
  ```
  There is **no accent setting**: the accent is one fixed cadApp design-system token (user answer 2). Later phases add fields (printer profile in Phase 6, model choice in Phase 8) as additive, `#[serde(default)]` keys.
- **Versioning (same rules as ADR 0005):**
  - Every field has a default, so a missing field never fails the load.
  - A known field with a bad value (wrong type, unknown enum variant, out of range, non-finite number) falls back to that field's default; the rest of the file still loads.
  - Unknown keys are kept in `extra` and written back unchanged.
  - A file with a **lower** `schema_version` is migrated with a chain of `migrate_vN_to_vN+1` steps over `serde_json::Value`.
  - A file with a **higher** `schema_version` (written by a newer cadApp) is loaded leniently but **never overwritten** in this session: settings changes apply in memory only, and one info toast says so.
- **Bounded read:** files over 1 MiB are treated as damaged. The read is synchronous at start (it's small) and must stay within the per-task 30 ms startup budget.
- **Writes:** debounced by about 500 ms after the last change, on a background task. Each write goes to `settings.json.tmp` in the same folder, then `File::sync_all`, then `rename` over `settings.json` (atomic on APFS). A pending write is flushed synchronously on quit.
- **Damaged file policy:** an empty, truncated, non-UTF-8, unparsable or oversized file never panics. The app loads defaults, renames the bad file to `settings.json.bad` (replacing any older `.bad`), and queues one warning toast ("Your settings file was damaged, so cadApp started with default settings."). If the rename fails, the app still runs on defaults, the damaged file is replaced only on the first real settings change, and the toast text is instead: "Your settings file was damaged, so cadApp started with default settings. It will be replaced when you change a setting." The first text is canonical; the second is its only variant, for the failed-rename case. Changing either wording means amending this ADR.
- **Errors:** a typed `SettingsError` (`thiserror`, allowed in `cad-app` by ADR 0007's placement row) with `Io`, `Parse` and `TooLarge` variants. An unwritable folder gives one error toast and the app keeps running with in-memory settings. Nothing in this path uses `unwrap`, `expect` or indexing that can panic.
- **Concurrency:** one writer per process. If two cadApp processes run at once, the last write wins; that's acceptable for preferences.

### No secrets in settings
- `Settings` has **no field that can hold a secret**. The Claude API key lives only in the Keychain under the reserved service above (PLAN.md Phase 8, CLAUDE.md).
- **Secret-key deny rule** (case-insensitive, applied to every key at any depth, including `extra`): a key is denied if it **equals** `api_key`, `token`, `secret` or `password`, or **ends with** `_key`, `_token`, `_secret` or `_password`. Denied keys are dropped on load and never written (logged by key name only, never by value).
- A unit test serializes `Settings` with every field set and asserts the output contains no `sk-ant-` substring and no denied key, and a second test feeds an `extra` map with denied keys (in mixed case) and checks they're gone after a load/save round trip.
- **Phase 8 note:** token usage and cost are shown per session; if anything is persisted, it's numbers only (counts and amounts, no prompts or responses). Phase 8 adds redaction tests for logs, HTTP debug output and `Debug` impls, so the API key can't leak through any of them.

## Consequences
**Easier:**
- Renaming the product later costs nothing: settings, keys and file associations survive.
- Settings are testable end to end in a temp folder, and inspectable by users and support.
- A damaged or newer settings file can't crash the app or silently lose data written by a newer version.

**Harder:**
- The bundle ID contains the GitHub account name. If the project ever moves to a domain it owns, the ID still stays (changing it would need a one-time migration of the settings folder and Keychain item, and would break file associations).
- Settings writes need care (debounce, flush on quit, atomic rename), and every new field needs a default and a lenient parse.

**Committed to:** the bundle ID `io.github.dalva8711.cad` and its derived identifiers; JSON settings in Application Support with `schema_version`, preserved unknown keys, atomic writes and the damaged-file policy; no secrets in settings.

## Revisit if
- The project is distributed through the Mac App Store (sandboxing moves Application Support into the container; settings would need a one-time migration). See ADR 0006 for the LGPL question that comes first.
- Settings grow large or change often enough that whole-file rewrites cost noticeable time (split into several files).
- Windows and Linux ports start (map the folder to `%APPDATA%` and `$XDG_CONFIG_HOME` under the same ID-derived name).
