/** R2 multipart transport part size. */
export const multipartPartBytes = 32 * 1024 ** 2;
/** Byte limit for a buffered attachment upload. */
export const cloudObjectLimit = 20 * 1024 ** 2;
export const recordTables = [
  "notebook_meta",
  "nodes",
  "assets",
  "resources",
  "notes",
  "note_revisions",
  "revision_resources",
  "annotations",
  "note_links",
  "note_text",
  "extension_data",
  "capture_receipts",
  "import_reports",
];
