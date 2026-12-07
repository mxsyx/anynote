import { browseSchema, captureAckObjectSchema } from "./cloud-capture.js";
import { assertAssets } from "./assets.js";
/** R2 multipart transport part size; assets remain whole objects in the backup format. */
export const multipartPartBytes = 32 * 1024 ** 2;

/** Byte limit for a single buffered upload (20 MiB). */
export const cloudObjectLimit = 20 * 1024 ** 2;

export interface DatabaseDescriptor {
  size: number;
  sha256: string;
  records: readonly {
    table: string;
    key: string;
    sha256: string;
    size: number;
  }[];
}

export function assertDatabaseRecords(database: DatabaseDescriptor) {
  if (
    !database ||
    !/^[a-f0-9]{64}$/.test(database.sha256) ||
    !Array.isArray(database.records) ||
    database.records.length > 100000
  )
    throw Error("数据库记录清单无效");
  const seen = new Set<string>();
  let size = 0;
  for (const record of database.records) {
    if (
      !record ||
      !recordTables.includes(record.table) ||
      typeof record.key !== "string" ||
      record.key.length > 2048 ||
      !/^[a-f0-9]{64}$/.test(record.sha256) ||
      !Number.isSafeInteger(record.size) ||
      record.size < 1 ||
      record.size > 1024 ** 2
    )
      throw Error("数据库记录无效");
    const identity = JSON.stringify([record.table, record.key]);
    if (seen.has(identity)) throw Error("数据库记录重复");
    seen.add(identity);
    size += record.size;
  }
  if (database.size !== size || size > cloudBackupBytes)
    throw Error("数据库记录大小无效");
}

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

/** Total database and attachment budget for a single Notebook backup (20 GiB). */
export const cloudBackupBytes = 20 * 1024 ** 3;

/** Collect all unique database records and whole attachments in a snapshot. */
export function objectDescriptors(
  m: Pick<
    import("@anynote/types/runtime.js").SnapshotManifest,
    "database" | "assets" | "browse" | "captureAcks"
  >,
) {
  assertDatabaseRecords(m.database);
  const objects = new Map<string, { hash: string; size: number }>();
  for (const record of m.database.records) {
    if (
      objects.has(record.sha256) &&
      objects.get(record.sha256)!.size !== record.size
    )
      throw Error("对象描述冲突");
    objects.set(record.sha256, { hash: record.sha256, size: record.size });
  }
  if (assertAssets(m.assets) + m.database.size > cloudBackupBytes)
    throw Error("备份总大小超限");
  for (const asset of m.assets) {
    if (
      objects.has(asset.sha256) &&
      objects.get(asset.sha256)!.size !== asset.size
    )
      throw Error("对象描述冲突");
    objects.set(asset.sha256, { hash: asset.sha256, size: asset.size });
  }
  const extras = [
    ...(m.browse ? browseSchema.parse(m.browse).objects : []),
    ...(m.captureAcks ? [captureAckObjectSchema.parse(m.captureAcks)] : []),
  ];
  for (const extra of extras) {
    if (objects.has(extra.hash) && objects.get(extra.hash)!.size !== extra.size)
      throw Error("对象描述冲突");
    objects.set(extra.hash, { hash: extra.hash, size: extra.size });
  }
  if ([...objects.values()].reduce((n, o) => n + o.size, 0) > cloudBackupBytes)
    throw Error("备份对象总大小超限");
  return objects;
}
