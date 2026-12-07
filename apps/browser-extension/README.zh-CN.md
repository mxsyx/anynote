# Anynote 浏览器扩展

[English](README.md) | 简体中文 | [项目概览](../../README.zh-CN.md)

Manifest V3 浏览器扩展，将网页选区和 ChatGPT 对话采集为带媒体的 Markdown。采集内容可导出为 `.anyclip` 包，也可发送到自托管的 Anynote 云端服务。

## 构建与安装

使用 Chrome 116+，或兼容侧边栏和扩展 API 的 Chromium 浏览器。开发需要 Node.js 24+，以及根目录 [package.json](../../package.json) 锁定版本的 pnpm。

所有命令均在仓库根目录运行：

```sh
pnpm install --frozen-lockfile
pnpm run build:browser
```

1. 打开 `chrome://extensions`，启用「开发者模式」。
2. 选择「加载已解压的扩展程序」，指定 `apps/browser-extension/dist`。
3. 从浏览器工具栏打开扩展，使用采集侧边栏。

修改源码后重新构建并重新加载扩展；刷新已打开的网页以更新内容脚本。

## 采集与导出

1. 在网页中选中内容，右键选择「采集到 AnyNote」；或在 ChatGPT 对话页点击「采集对话」。
2. 采集时按提示授权媒体访问，媒体会自动下载；在侧边栏检查标题和 Markdown 正文。
3. 选择「导出 .anyclip」，然后在[桌面端](../desktop/README.zh-CN.md)通过「导入网页 → 采集包」导入文件。

导出文件无需配置云端。「复制 Markdown」仅复制文本，不嵌入媒体文件。媒体下载失败时，导出的采集包会记录缺失情况。

每次采集都是临时的：新采集会替换上一次内容，刷新或关闭侧边栏会清空内容与媒体。请在离开前导出采集包或导入云端。

## 云端配对

扩展、桌面端和 [Cloudflare 服务](../cloudflare-sync/README.zh-CN.md)应使用匹配版本。

1. 在桌面端配置云端同步连接。
2. 点击桌面端侧栏的云朵按钮，进入「备份与恢复 → 采集设备」，生成并复制一次性配对码。
3. 打开扩展设置，填写 HTTPS Worker 根地址和配对码，允许访问服务站点。
4. 在桌面端同步笔记本后，刷新扩展的云端目录，选择笔记本和导入位置。
5. 返回采集页，点击「导入云端」。内容进入云端采集箱，在桌面端下次同步时归入所选目录。

扩展通过配对可浏览所有已同步笔记本，并选择采集内容的保存位置；不要在配对码字段中填写 `APP_TOKEN` 或 Cloudflare 管理凭据。授权保存在当前浏览器会话中。退出登录会清除本地会话；如需永久撤销权限，应在桌面端撤销对应采集设备。

云端浏览读取当前已同步的笔记。仅已同步的采集副本可以清理，清理后保留回执，不删除已导入的笔记。

## 验证

```sh
pnpm exec playwright install chromium
pnpm run test:browser
```

浏览器检查会构建扩展，并运行采集与界面冒烟测试。可通过 `CAPTURE_CHROMIUM` 指定兼容的已安装 Chromium 可执行文件。本地检查不代表已部署的云端服务通过验证；同步验证见[服务指南](../cloudflare-sync/README.zh-CN.md#验证)。
