# Anynote

[English](README.md) | 简体中文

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

## 验证与候选包

```sh
cargo test --locked --workspace
python3 scripts/check-rust-workspace.py
pnpm run test:retained
python3 scripts/test-rust-release.py
python3 scripts/rust-release.py build --dir
```

PDF 预览使用系统 WebView，GPUI/真实窗口测试需相应平台环境。候选包只包含原生桌面运行闭包。本地构建不代表真实签名、跨平台或最终发布验收。

`python3 scripts/rust-release.py build` 在当前平台生成 macOS DMG 或 Linux x64 RPM，输出到 `targets/`；`--dir` 只生成目录。Linux 打包需要 `rpmbuild`、`rpm`、`rpm2cpio`、`cpio`（Fedora 安装 `rpm-build rpm cpio`；Ubuntu 安装 `rpm rpm2cpio cpio`）。RPM 安装命令为 `sudo dnf install ./anynote-*.x86_64.rpm`，卸载为 `sudo dnf remove anynote`；笔记本和用户配置不属于安装包，卸载不会删除它们。

Linux CI 在 Ubuntu 24.04 构建，并在 Fedora 43 容器中检查 RPM 依赖安装、程序自检、重新安装和卸载。其他 RPM 发行版仍需单独验证系统库兼容性。候选 RPM 不签名，沿用默认候选包流程。

## 数据与能力

编辑器支持 LaTeX 数学公式：输入 `$x^2$` 创建行内公式，输入 `$$` 后按 Enter 插入公式块，也可以从插入菜单选择。点击公式可编辑源码。公式在本机排版，以 Markdown 保存和复制，并支持撤销、重做。不支持的表达式保留源码并显示可编辑的错误状态。

Notebook 使用 schema v5 SQLite 与不可变附件；当前正文、回收站、批注及既有扩展业务数据保全。开发构建（包括 `npm run dev`）默认使用仓库根目录的 `.anynote-dev/`，Release 构建默认使用 `~/Documents/Anynote/`；`ANYNOTE_RUST_STATE_DIR` 可显式覆盖。旧数据不会自动迁移。

已知插件业务迁为内置功能，新桌面不提供通用插件加载、SDK 分发或 QuickJS 宿主。保留 `extension_data` 等数据字段不等于保留插件机制，也不能因字段名称删除用户数据。

备份与恢复仅保留本地和云端两个入口：本地选择一个目录，云端填写一个服务地址和访问令牌；每次手动备份全部笔记本及其内容，进度、取消、重试和恢复均在对应入口中完成。历史按整次备份展示，恢复该次备份中的全部笔记本，创建新笔记本并保留现有数据。本地各批次独立保存；云端要求 Worker 支持 `backup-sets-v1`，不完整的批次不可整次恢复。

Cloudflare 同时提供双向记录同步、备份与恢复。D1 保存笔记数据与版本，R2 仅保存附件；在「云端」点击「立即同步」拉取并提交变化，或点击「立即备份」保存独立历史版本。同步保留笔记本身份，备份恢复创建独立副本。同一记录的并发修改会报冲突并保留两端内容。浏览器扩展用于网页/对话采集与云端浏览。

## 自托管云端服务

准备自己的 Cloudflare 账号并开通 R2，在仓库根目录运行（Node.js ≥24，pnpm 版本见 `package.json`）：

```sh
pnpm install --frozen-lockfile
pnpm exec wrangler login
pnpm run cloud:deploy
```

默认资源名称为 `anynote`，同账号内的同名资源直接复用，不存在时创建。可运行 `pnpm run cloud:deploy --name my-anynote --location apac` 指定名称和新建区域，也可用 `--d1-location`、`--r2-location` 分别指定；已有资源保留原区域。

部署完成后，将服务地址和终端提示的 `secrets.json` 中的 `APP_TOKEN` 填入 Anynote 的云端备份设置。请安全备份 `.cloudflare-production/`；自定义名称的部署状态保存在其 `deployments/<名称>/` 子目录，升级时保留状态并传入相同 `--name`。部署、升级、维护和独立验收环境的说明见 [自托管指南](apps/cloudflare-backup/README.md)。
