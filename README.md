# Anynote

English | [简体中文](README.zh-CN.md)

A local-first personal note-taking app. The desktop app uses Rust + GPUI Kit and supports only macOS arm64 (Apple Silicon) and Linux x64. Windows and Intel Macs are no longer supported. The browser capture extension and Cloudflare Worker use TypeScript.

## Development

```sh
# Rust desktop app; the toolchain is pinned in rust-toolchain.toml
cargo build --locked -p anynote-desktop
npm run dev

# Standalone browser extension and Worker: Node >=24; see package.json for the pnpm version
pnpm install --frozen-lockfile
pnpm run build:browser
pnpm run build:worker
```

The root `dev`, `desktop`, `start`, `build`, and `test` commands all target Rust. `test:ts` validates the retained protocols and Worker, while `test:retained` validates interoperability with Rust. Reference tools for the legacy client run only in a separate directory pinned to a specific commit.

## Dependency Upgrades and Local Patches

The root `Cargo.toml` uses `[patch.crates-io]` to resolve dependencies to local versions in `vendor/`. These contain upstream source code and AnyNote patches. Upgrading dependencies does not automatically migrate these patches, and a successful build alone does not establish that an upgrade is complete.

When upgrading GPUI Kit and related dependencies, check whether upstream has resolved each of the following issues and whether the local patches are still necessary:

| Dependency                   | Issues or capabilities to verify                                                                                                                                                         |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `gpui-component`             | Whether button focus borders distinguish keyboard navigation from mouse interaction, including focus restoration after a menu closes                                                     |
| `gpui-base`                  | Rich-text colors, fonts, mixed font sizes, and alignment; consistency of line wrapping, cursors, selections, and hit testing; color-value precision and test support in the color picker |
| `gpui-pre`, `gpui-pre-macos` | Whether quitting can be intercepted to wait for saving, and whether IME composition can be finalized correctly without losing uncommitted text                                           |
| `gpui-pre-wgpu`              | Whether variable font weights propagate correctly through fallback fonts, metrics, caching, and rasterization                                                                            |
| `gpui-pre-apple`             | Whether synthetic italics and glyph caching work correctly for fallback fonts, including Chinese fonts, when italic glyphs are unavailable                                               |

Upgrade process:

1. Compare local changes against the original upstream source for the current version. Consult `ANYNOTE-PATCH.md` or `ANYNOTE-PATCHES.md` in each dependency directory, where available, to confirm the purpose of each patch. Patch notes do not replace an actual diff review.
2. Review the upstream implementation and changelog for the target version. Reproduce the original issue and run the relevant regression checks without the corresponding local patch. When upstream provides an equivalent public API, prefer migrating application calls to it.
3. **Remove patches once the upstream fix has been verified; do not carry them forward mechanically.** If all patches for a dependency are no longer needed, also remove its `[patch.crates-io]` entry and `vendor/` copy, and update the lockfile.
4. For patches that are still required, migrate only the necessary changes and update the source version, rationale for retention, verification steps, and removal criteria. Do not overwrite the new source with the old version's directory.
5. Verify actual behavior for the relevant features and affected platforms, especially editor layout, font rendering, IME input, and saving on exit. Keep necessary behavioral regression coverage, but do not retain tests that only target removed APIs or old implementations.

## Verification and Candidate Packages

```sh
cargo test --locked --workspace
python3 scripts/check-rust-workspace.py
pnpm run test:retained
python3 scripts/test-rust-release.py
python3 scripts/rust-release.py build --dir
```

PDF previews use the system WebView. GPUI and real-window tests require the corresponding platform environment. Candidate packages contain only the native desktop app and its runtime dependencies. Local builds do not establish that signing, cross-platform validation, or final release acceptance has passed.

`python3 scripts/rust-release.py build` generates a macOS DMG or Linux x64 RPM for the current platform in `targets/`; `--dir` produces only a directory. Linux packaging requires `rpmbuild`, `rpm`, `rpm2cpio`, and `cpio` (install `rpm-build rpm cpio` on Fedora or `rpm rpm2cpio cpio` on Ubuntu). Install the RPM with `sudo dnf install ./anynote-*.x86_64.rpm` and uninstall it with `sudo dnf remove anynote`. Notebooks and user settings are not part of the package and are preserved when it is uninstalled.

Linux CI builds on Ubuntu 24.04 and checks RPM dependency installation, the application self-check, reinstallation, and uninstallation in a Fedora 43 container. Other RPM distributions still require separate system-library compatibility checks. Candidate RPMs are unsigned, following the default candidate-package workflow.

## Data and Capabilities

The editor supports LaTeX math: type `$x^2$` for an inline formula, or type `$$` and press Enter to insert a math block. Both are also available in the insert menu. Click a formula to edit its source. Formulas render locally, remain Markdown when saved or copied, and participate in undo/redo. Unsupported expressions retain their source and show an editable error state.

Notebooks use schema v5 SQLite databases and immutable attachments. Existing document content, trash, annotations, and extension business data are preserved. Development builds (including `npm run dev`) default to `.anynote-dev/` at the repository root, while release builds default to `~/Documents/Anynote/`. Set `ANYNOTE_RUST_STATE_DIR` to override the location explicitly. Legacy data is not migrated automatically.

Known plugin features have been migrated to built-in functionality. The new desktop app does not provide general-purpose plugin loading, SDK distribution, or a QuickJS host. Retaining data fields such as `extension_data` does not mean retaining the plugin mechanism, and field names are not a reason to delete user data.

Local backup saves all notebooks to a selected directory. Restoring a backup creates independent notebooks and preserves current data.

Cloud provides one action, **Sync now**, to exchange local and remote changes and discover notebooks from other devices. Sync history records this device's task times, results and details; it is not a list of restorable snapshots. Conflicts offer **Keep local**, **Use cloud**, and **Keep both**. The choice applies to conflicts in the named notebook; other changes still sync in both directions. Keep both preserves the complete local notebook as a separate synchronized copy and uses cloud versions for conflicting records in the original. Choices are checked against the reviewed versions; later edits require a fresh review. Synchronization is manually triggered.

D1 stores synchronized records and changes; R2 stores attachments. Cloud browsing reads the current synchronized data. Browser captures are imported and acknowledged through synchronization. Independent cloud backup, restore, writer takeover and retention operations have been removed.

## Self-hosted Cloud Service

Use your own Cloudflare account with R2 enabled. From the repository root, with Node.js ≥24 and the pnpm version specified in `package.json`, run:

```sh
pnpm install --frozen-lockfile
pnpm exec wrangler login
pnpm run cloud:deploy
```

Resources default to `anynote`. Existing resources with the same name in your account are reused; missing resources are created. Use `pnpm run cloud:deploy --name my-anynote --location apac` to choose a name and creation location hint, or `--d1-location` and `--r2-location` for separate hints. Existing resources keep their locations.

Enter the service URL and the `APP_TOKEN` from the `secrets.json` path printed by the command in Anynote's cloud sync settings. Keep a secure backup of `.cloudflare-production/`. Custom deployments store their state under `deployments/<name>/`; preserve that state and pass the same `--name` when upgrading. See the [self-hosting guide (Chinese)](apps/cloudflare-backup/README.md) for deployment, upgrades, maintenance, and the separate acceptance environment.
