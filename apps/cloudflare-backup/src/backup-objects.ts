import { objectDescriptors } from "@anynote/protocol/cloud-objects.js";
import type { SnapshotManifest, WorkerEnv } from "@anynote/types/runtime.js";

export async function missingObjects(
  env: WorkerEnv,
  book: string,
  manifest: SnapshotManifest,
) {
  const descriptors = [...objectDescriptors(manifest).values()];
  const assets = new Set(manifest.assets.map((asset) => asset.sha256));
  const missing: string[] = [];
  for (let at = 0; at < descriptors.length; at += 5000) {
    const page = descriptors.slice(at, at + 5000);
    const rows = (
      await env.DB.prepare(
        `SELECT c.hash,c.size,c.verified,d.size AS data_size FROM asset_catalog c LEFT JOIN data_objects d ON d.key='objects/'||c.notebook_id||'/'||c.hash AND d.part=0 WHERE c.notebook_id=? AND c.hash IN (SELECT value FROM json_each(?))`,
      )
        .bind(book, JSON.stringify(page.map((d) => d.hash)))
        .all()
    ).results;
    const known = new Map(rows.map((row) => [row.hash, row]));
    for (const descriptor of page) {
      const row = known.get(descriptor.hash);
      if (!row?.verified || row.size !== descriptor.size) {
        missing.push(descriptor.hash);
        continue;
      }
      const size = assets.has(descriptor.hash)
        ? (await env.BUCKET.head(`objects/${book}/${descriptor.hash}`))?.size
        : row.data_size;
      if (size !== descriptor.size) missing.push(descriptor.hash);
    }
  }
  return missing;
}
