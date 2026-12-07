# Anynote

[English](README.md) | 简体中文

本地优先的个人笔记应用，包含 Rust + GPUI Kit 原生桌面端、浏览器采集扩展，以及可选的自托管 Cloudflare 同步服务。

桌面端支持 macOS arm64（Apple Silicon）和 Linux x64，不支持 Windows 和 Intel Mac。

## 应用

| 应用                                                    | 文档内容                                    |
| ------------------------------------------------------- | ------------------------------------------- |
| [桌面端](apps/desktop/README.zh-CN.md)                  | 开发、本地数据、备份、打包与依赖补丁        |
| [浏览器扩展](apps/browser-extension/README.zh-CN.md)    | 安装、网页与 ChatGPT 采集、云端配对         |
| [Cloudflare Sync](apps/cloudflare-sync/README.zh-CN.md) | 自托管部署、升级、维护、同步行为与 API 参考 |

## 快速开始

通过 rustup 安装 Rust，并安装 Node.js 24+ 和 npm，然后在仓库根目录运行：

```sh
cargo run --locked -p anynote-desktop
```

原生构建依赖见[桌面端指南](apps/desktop/README.zh-CN.md#开发)。浏览器扩展与 Worker 开发还需使用 [package.json](package.json) 锁定版本的 pnpm。

## 仓库结构

- `apps/`：上述三个应用。
- `crates/`：Rust 核心、存储、服务与编辑器库。
- `packages/`：共享的 TypeScript 类型、协议、采集与导入包。
- `scripts/`：构建、部署、验证与发布工具。
- `vendor/`：带本地补丁的 Rust 依赖，维护方式见[补丁维护指南](apps/desktop/README.zh-CN.md#依赖升级与本地补丁)。

版本变更见 [CHANGELOG.md](CHANGELOG.md)，许可证为 [MIT](LICENSE)。
