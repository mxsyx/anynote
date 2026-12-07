# Anynote 桌面端

[English](README.md) | 简体中文 | [项目概览](../../README.zh-CN.md)

使用 Rust + GPUI Kit 构建的本地优先桌面笔记应用。

## 开发

本文所有命令均在仓库根目录运行。

- 使用 macOS arm64（Apple Silicon）或 Linux x64，不支持 Windows 和 Intel Mac。
- 通过 rustup 安装 Rust，工具链版本由 [rust-toolchain.toml](../../rust-toolchain.toml) 锁定。
- 安装 Node.js 24+ 和 npm。Cargo 会自动使用 npm 构建内置白板，首次构建需要访问 npm registry。
- macOS 需安装 Xcode Command Line Tools；Linux 原生依赖见 [Rust CI 工作流](../../.github/workflows/rust.yml)。

```sh
cargo build --locked -p anynote-desktop
cargo run --locked -p anynote-desktop
```

根目录的 `dev`、`desktop`、`start` npm 脚本启动桌面端，`build` 构建桌面端，`test` 运行 Rust 工作区测试。

## 数据与能力

按住 Command/Ctrl 点击图片可增减选择，Shift 点击可连续选择图片。选中多张后，右键「编组」创建宫格布局。点击宫格可选中，在正文中直接输入行列数并点击「应用」。宫格占满正文宽度，图片按文档顺序排列、按宽高比完整缩放进格子。右键宫格选择「拆分」后，每张图片占满正文宽度。编组、调整布局和拆分均支持保存、撤销和重做。

键盘选中图片后，Shift + 上/下方向键可扩展选择；Command/Ctrl + Alt + G 创建宫格，Escape 取消选择。

编辑器支持 LaTeX 数学公式：输入 `$x^2$` 创建行内公式，输入 `$$` 后按 Enter 插入公式块，也可以从插入菜单选择。点击公式可编辑源码。公式在本机排版，以 Markdown 保存和复制，并支持撤销、重做。不支持的表达式保留源码并显示可编辑的错误状态。

Notebook 使用 schema v5 SQLite 与不可变附件；当前正文、回收站、批注及既有扩展业务数据保全。开发构建（包括 `npm run dev`）默认使用仓库根目录的 `.anynote-dev/`，Release 构建默认使用 `~/Documents/Anynote/`；`ANYNOTE_RUST_STATE_DIR` 可显式覆盖。旧数据不会自动迁移。

已知插件业务迁为内置功能，新桌面不提供通用插件加载、SDK 分发或 QuickJS 宿主。保留 `extension_data` 等数据字段不等于保留插件机制，也不能因字段名称删除用户数据。

本地备份将全部笔记本保存到所选目录。恢复备份会创建独立笔记本，并保留现有数据。

## 云端同步与浏览器采集

配置[自托管 Cloudflare 服务](../cloudflare-sync/README.zh-CN.md)后，通过「立即同步」与其他设备交换变化。冲突选择、同步记录、部署和验证方式见服务指南。

[浏览器扩展](../browser-extension/README.zh-CN.md)支持采集网页选区和 ChatGPT 对话。可在桌面端的网页导入入口导入 `.anyclip` 文件，也可将扩展与云端服务配对，在下次同步时接收采集内容。

## 验证与候选包

```sh
cargo test --locked --workspace
python3 scripts/check-rust-workspace.py
python3 scripts/test-rust-release.py
python3 scripts/rust-release.py build --dir
```

PDF 预览使用系统 WebView，GPUI/真实窗口测试需相应平台环境。候选包只包含原生桌面运行闭包。本地构建不代表真实签名、跨平台或最终发布验收。

`python3 scripts/rust-release.py build` 在当前平台生成 macOS DMG 或 Linux x64 RPM，输出到 `targets/`；`--dir` 只生成目录。Linux 打包需要 `rpmbuild`、`rpm`、`rpm2cpio`、`cpio`（Fedora 安装 `rpm-build rpm cpio`；Ubuntu 安装 `rpm rpm2cpio cpio`）。RPM 安装命令为 `sudo dnf install ./anynote-*.x86_64.rpm`，卸载为 `sudo dnf remove anynote`；笔记本和用户配置不属于安装包，卸载不会删除它们。

Linux CI 在 Ubuntu 24.04 构建，并在 Fedora 43 容器中检查 RPM 依赖安装、程序自检、重新安装和卸载。其他 RPM 发行版仍需单独验证系统库兼容性。候选 RPM 不签名，沿用默认候选包流程。

## 依赖升级与本地补丁

根 `Cargo.toml` 通过 `[patch.crates-io]` 使用 `vendor/` 中的本地依赖版本。它们包含上游源码和 AnyNote 补丁；升级依赖不会自动迁移这些补丁，也不能仅凭编译通过认定升级完成。

升级 GPUI Kit 及相关依赖时，应逐项检查以下问题是否已由上游解决，以及本地补丁是否仍有必要：

| 依赖                         | 需要验证的问题或能力                                                                                       |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `gpui-component`             | 按钮焦点边框是否区分键盘导航与鼠标操作，包括菜单关闭后的焦点恢复                                           |
| `gpui-base`                  | 富文本颜色、字体、混合字号与对齐，以及换行、光标、选区和命中测试的一致性；颜色选择器的颜色值精度与测试支持 |
| `gpui-pre`、`gpui-pre-macos` | 退出前能否拦截并等待保存；能否正确结束输入法组合输入，避免丢失尚未提交的文字                               |
| `gpui-pre-wgpu`              | 可变字体字重是否正确传递到回退字体、度量、缓存和栅格化                                                     |
| `gpui-pre-apple`             | 缺少斜体字形时，中文等回退字体的斜体合成及字形缓存是否正确                                                 |

升级流程：

1. 对照当前版本的原始源码核对本地差异，结合各依赖目录内的 `ANYNOTE-PATCH.md` 或 `ANYNOTE-PATCHES.md`（如有）确认补丁用途；补丁说明不能替代实际差异检查。
2. 检查目标版本的上游实现和变更记录，在不含对应本地补丁的版本上复现原问题、运行相关回归验证。上游提供等效公开接口时，优先迁移应用调用。
3. **上游已解决且验证通过的补丁应移除，不应机械搬到新版本。** 若某个依赖的全部补丁都已不再需要，同时删除对应的 `[patch.crates-io]` 条目和 `vendor/` 副本，更新锁文件。
4. 仍需保留的补丁只迁移必要差异，更新来源版本、保留原因、验证方式和移除条件；不要直接用旧版目录覆盖新版源码。
5. 验证相关功能及受影响平台的真实行为，尤其是编辑器排版、字体渲染、输入法和退出保存。保留必要的行为回归覆盖，不保留仅针对已删除接口或旧实现的测试。
