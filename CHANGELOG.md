# Changelog

## v0.1.0

Initial preview release with local-first desktop notes, browser capture, and self-hosted cloud sync.

### Desktop and Notes

- Native desktop app for macOS arm64 (Apple Silicon) and Linux x64, with DMG and RPM packages respectively.
- Manage multiple notebooks and folders, move and copy notes, restore items from the trash, and search Markdown notes.
- Edit Markdown with headings, lists, task lists, blockquotes, code blocks, tables, images, collapsible blocks, and callouts, with a formatting toolbar and find and replace.
- Write inline and block LaTeX formulas with local rendering, source editing, undo, and redo. Expressions that cannot be rendered retain their source.
- Use built-in whiteboard and video features, and preview PDFs.
- Store notebooks and attachments locally, preserving content revisions, trash, and annotations.

### Import, Export, and Capture

- Import Markdown, HTML, web URLs, and files, with import previews and media retries.
- Export Markdown notes with their attachments as ZIP files, or export a notebook's current content as a Markdown directory or ZIP file.
- Capture webpage selections and ChatGPT conversations with the browser extension, then export them as `.anyclip` files or add them to notes through cloud sync.
- Browse synced notebooks from the browser extension.

### Local Backup and Cloud Sync

- Back up all notebooks to a selected local directory, with verification and restore support. Restoring creates separate notebooks and preserves existing data.
- Self-host the cloud service on Cloudflare, using a Worker for the API, D1 for synced records and change logs, and R2 for attachments.
- Run manual two-way sync with “Sync now” and discover notebooks from other devices. Sync history shows task times, results, and details for the current device.
- Resolve sync conflicts by keeping the local version, using the cloud version, or keeping both. Non-conflicting changes continue to sync in both directions; keeping both saves the complete local notebook as a separate copy.
- Sync large attachments with resumable downloads.
- Deploy with `pnpm run cloud:deploy`, with configurable resource names and creation regions.

### Compatibility and Limitations

- Windows and Intel Macs are not supported.
- Cloud sync does not run automatically in the background. Sync history contains task records, not restorable snapshots; use local backups for recovery.
- Use matching versions of the desktop app, browser extension, and cloud service.
