# Anynote Browser Extension

English | [简体中文](README.zh-CN.md) | [Project overview](../../README.md)

A Manifest V3 extension for capturing webpage selections and ChatGPT conversations as Markdown with media. Captures can be exported as `.anyclip` packages or sent to a self-hosted Anynote cloud service.

## Build and Install

Use Chrome 116+ or a Chromium browser with compatible side panel and extension APIs. Development requires Node.js 24+ and the pnpm version pinned in the root [package.json](../../package.json).

Run all commands from the repository root:

```sh
pnpm install --frozen-lockfile
pnpm run build:browser
```

1. Open `chrome://extensions` and enable **Developer mode**.
2. Choose **Load unpacked** and select `apps/browser-extension/dist`.
3. Open the extension from the browser toolbar to use the capture side panel.

After changing source files, rebuild and reload the extension. Reload open webpages to refresh their content scripts.

## Capture and Export

1. Select content on a webpage and choose **采集到 AnyNote** from the context menu, or click **采集对话** on a ChatGPT conversation page.
2. Review the title and Markdown body in the side panel. Use **下载媒体** to fetch media, granting access to the relevant sites when requested.
3. Choose **导出 .anyclip**, then import the file in the [desktop app](../desktop/README.md) through **Import webpage → Capture package**.

Cloud setup is optional for file export. **复制 Markdown** copies text without embedding media files. If media cannot be downloaded, the exported package records what is missing.

## Cloud Pairing

Use matching versions of the extension, desktop app, and [Cloudflare service](../cloudflare-sync/README.md).

1. Configure the desktop app's cloud sync connection and sync the target notebook.
2. Click the cloud button in the desktop sidebar, then open **Backup and restore → Cloud sync → Capture devices…**. Choose a notebook and generate and copy a one-time pairing code.
3. Open the extension settings, enter the HTTPS Worker root URL and pairing code, and allow access to the service origin.
4. Refresh the cloud directory and select the import destination.
5. Return to the capture panel and choose **导入云端**. The capture enters the cloud inbox and is imported into the selected directory on the next desktop sync.

The extension receives a restricted credential through pairing; do not enter `APP_TOKEN` or Cloudflare management credentials in the pairing field. Authorization is stored for the current browser session. Signing out clears the local session; revoke the capture device in the desktop app to permanently revoke its access.

Cloud browsing reads the current synchronized notes. Only synchronized capture copies can be cleaned up; their receipts remain, and cleanup does not delete the imported notes.

## Verification

```sh
pnpm exec playwright install chromium
pnpm run test:browser
```

The browser checks build the extension and run capture and UI smoke tests. Set `CAPTURE_CHROMIUM` to use a compatible installed Chromium executable. These local checks do not establish that a deployed cloud service works; see the [service validation guide](../cloudflare-sync/README.md#verification) for sync checks.
