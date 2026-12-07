import type { WorkerEnv } from "@anynote/types/runtime.js";

const encoder = new TextEncoder();
const partBytes = 512 * 1024;

/** Structured notebook content lives in D1; only attachment bytes use the bucket. */
export function dataStore(env: WorkerEnv) {
  async function head(key: string) {
    const row = await env.DB.prepare(
      "SELECT size,etag,uploaded FROM data_objects WHERE key=? AND part=0",
    )
      .bind(key)
      .first();
    return row
      ? {
          size: row.size as number,
          etag: row.etag as string,
          uploaded: new Date(row.uploaded),
        }
      : env.BUCKET.head(key);
  }
  return {
    head,
    async put(key: string, input: string | ArrayBuffer | Uint8Array) {
      const data =
        typeof input === "string"
          ? encoder.encode(input)
          : new Uint8Array(input);
      if (data.length > 20 * 1024 ** 2) throw Error("D1_OBJECT_BUDGET");
      const etag = Array.from(
        new Uint8Array(await crypto.subtle.digest("SHA-256", data)),
        (b) => b.toString(16).padStart(2, "0"),
      ).join("");
      const uploaded = Date.now();
      const statements = [
        env.DB.prepare("DELETE FROM data_objects WHERE key=?").bind(key),
      ];
      for (
        let offset = 0;
        offset < Math.max(1, data.length);
        offset += partBytes
      )
        statements.push(
          env.DB.prepare("INSERT INTO data_objects VALUES(?,?,?,?,?,?)").bind(
            key,
            offset / partBytes,
            data.slice(offset, offset + partBytes),
            data.length,
            etag,
            uploaded,
          ),
        );
      await env.DB.batch(statements);
    },
    async get(
      key: string,
      options?: { range: { offset: number; length: number } },
    ) {
      const rows = (
        await env.DB.prepare(
          "SELECT body,size,etag,uploaded FROM data_objects WHERE key=? ORDER BY part",
        )
          .bind(key)
          .all()
      ).results;
      if (!rows.length) return env.BUCKET.get(key, options);
      const data = new Uint8Array(rows[0].size);
      let at = 0;
      for (const row of rows) {
        const bytes = new Uint8Array(row.body);
        data.set(bytes, at);
        at += bytes.length;
      }
      if (at !== data.length) throw Error("D1_OBJECT_INCOMPLETE");
      const selected = options
        ? data.slice(
            options.range.offset,
            options.range.offset + options.range.length,
          )
        : data;
      return {
        size: data.length,
        body: new Response(selected).body!,
        arrayBuffer: async () => selected.buffer,
      };
    },
    async delete(key: string) {
      await env.DB.prepare("DELETE FROM data_objects WHERE key=?")
        .bind(key)
        .run();
      await env.BUCKET.delete(key);
    },
    async list({
      prefix,
      cursor,
      limit = 1000,
    }: {
      prefix: string;
      cursor?: string;
      limit?: number;
    }) {
      if (cursor?.startsWith("r2:")) {
        const page = await env.BUCKET.list({
          prefix,
          cursor: cursor.slice(3) || undefined,
          limit,
        });
        return {
          ...page,
          cursor: page.truncated ? "r2:" + page.cursor : undefined,
        };
      }
      const after = cursor?.startsWith("d1:") ? cursor.slice(3) : "";
      const rows = (
        await env.DB.prepare(
          "SELECT key,size,etag,uploaded FROM data_objects WHERE part=0 AND key>=? AND key<? AND key>? ORDER BY key LIMIT ?",
        )
          .bind(prefix, prefix + "\uffff", after, limit)
          .all()
      ).results;
      return {
        objects: rows.map((r) => ({
          key: r.key as string,
          size: r.size as number,
          etag: r.etag as string,
          uploaded: new Date(r.uploaded),
        })),
        truncated: true,
        cursor: rows.length === limit ? "d1:" + rows.at(-1)!.key : "r2:",
      };
    },
  };
}
