# Anynote

English | [简体中文](README.zh-CN.md)

A local-first personal note-taking app with a native Rust + GPUI Kit desktop app, a browser capture extension, and an optional self-hosted Cloudflare sync service.

The desktop app supports macOS arm64 (Apple Silicon) and Linux x64. Windows and Intel Macs are not supported.

## Apps

| App                                                   | Documentation                                                         |
| ----------------------------------------------------- | --------------------------------------------------------------------- |
| [Desktop](apps/desktop/README.md)                     | Development, local data, backup, packaging, and dependency patches    |
| [Browser extension](apps/browser-extension/README.md) | Installation, webpage and ChatGPT capture, and cloud pairing          |
| [Cloudflare Sync](apps/cloudflare-sync/README.md)     | Self-hosting, upgrades, maintenance, sync behavior, and API reference |

## Quick Start

Install Rust through rustup and Node.js 24+ with npm, then run from the repository root:

```sh
cargo run --locked -p anynote-desktop
```

See the [desktop guide](apps/desktop/README.md#development) for native build prerequisites. Browser extension and Worker development additionally use the pnpm version pinned in [package.json](package.json).

## Repository

- `apps/`: the three applications above.
- `crates/`: Rust core, storage, services, and editor libraries.
- `packages/`: shared TypeScript types, protocols, capture, and import packages.
- `scripts/`: build, deployment, validation, and release tools.
- `vendor/`: patched Rust dependencies; see the [patch maintenance guide](apps/desktop/README.md#dependency-upgrades-and-local-patches).

Release history: [CHANGELOG.md](CHANGELOG.md). License: [MIT](LICENSE).
