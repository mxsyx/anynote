# Anynote

本地优先的个人笔记应用，桌面使用 Rust + GPUI Kit，仅支持 macOS arm64（Apple Silicon）和 Linux x64，不再支持 Windows 或 Intel Mac。浏览器采集扩展与 Cloudflare Worker 使用 TypeScript.

## 开发

```sh
# Rust 桌面，工具链由 rust-toolchain.toml 锁定
cargo build --locked -p anynote-desktop
npm run dev

# 独立浏览器扩展与 Worker：Node >=24，pnpm 版本见 package.json
pnpm install --frozen-lockfile
pnpm run build:browser
pnpm run build:worker
```

根 `dev`、`desktop`、`start`、`build`、`test` 命令均指向 Rust；`test:ts` 验证保留的协议与 Worker，`test:retained` 验证 Rust 互通。旧端参考工具仅在固定提交的独立目录运行。

## 验证与候选包

```sh
cargo test --locked --workspace
python3 scripts/check-rust-workspace.py
pnpm run test:retained
python3 scripts/test-rust-release.py
python3 scripts/rust-release.py build --dir
```

PDF 预览使用系统 WebView，GPUI/真实窗口测试需相应平台环境。候选包只包含原生桌面运行闭包。本地构建不代表真实签名、跨平台或最终发布验收。

## 数据与能力

Notebook 使用 schema v5 SQLite 与不可变附件；当前正文、回收站、批注及既有扩展业务数据保全。开发构建（包括 `npm run dev`）默认使用仓库根目录的 `.anynote-dev/`，Release 构建默认使用 `~/Documents/Anynote/`；`ANYNOTE_RUST_STATE_DIR` 可显式覆盖。旧数据不会自动迁移。

已知插件业务迁为内置功能，新桌面不提供通用插件加载、SDK 分发或 QuickJS 宿主。保留 `extension_data` 等数据字段不等于保留插件机制，也不能因字段名称删除用户数据。

Cloudflare 提供备份与恢复，不是双向同步；浏览器扩展用于网页/对话采集与云端浏览。部署和服务资料见 [Worker](apps/cloudflare-backup/README.md)。
