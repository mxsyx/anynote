import { syncRoutes } from "./sync.js";
import { captureRoutes } from "./capture.js";
import type { WorkerEnv } from "@anynote/types/runtime.js";
const response = (body: unknown, status = 200) =>
  Response.json(body, { status, headers: { "Cache-Control": "no-store" } });

export default {
  async fetch(request: Request, env: WorkerEnv) {
    try {
      if (!env.APP_TOKEN)
        return response({ error: "服务未配置 APP_TOKEN" }, 503);
      const supplied = request.headers.get("Authorization") || "",
        expected = "Bearer " + env.APP_TOKEN;
      let mismatch = supplied.length ^ expected.length;
      for (let i = 0; i < expected.length; i++)
        mismatch |= (supplied.charCodeAt(i) || 0) ^ expected.charCodeAt(i);
      const captured = await captureRoutes(request, env, mismatch === 0);
      if (captured) return captured;
      if (mismatch) return response({ error: "鉴权失败" }, 401);
      const path = new URL(request.url).pathname;
      if (path === "/v1/capabilities" && request.method === "GET")
        return response({
          protocolVersion: 1,
          schemaVersions: [5],
          capabilities: [
            "d1-records-v1",
            "record-sync-v1",
            "transfer-resume-v1",
            "capture-v1",
            "browse-sync-v1",
          ],
          objectMaxBytes: 20 * 1024 ** 2,
        });
      const synced = await syncRoutes(request, env);
      if (synced) return synced;
      const matched = path.match(/^\/v1\/notebooks\/([a-f0-9-]{36})(\/.*)$/);
      if (!matched) return response({ error: "接口不存在" }, 404);
      const [, notebookId, tail] = matched;
      // Download a verified object.
      const object = tail.match(/^\/objects\/([a-f0-9]{64})$/);
      if (object && request.method === "GET") {
        const verified = await env.DB.prepare(
          "SELECT verified,size FROM asset_catalog WHERE notebook_id=? AND hash=?",
        )
          .bind(notebookId, object[1])
          .first();
        if (!verified?.verified) return response({ error: "对象未验证" }, 404);
        const range = request.headers.get("range");
        const match = range?.match(/^bytes=(\d+)-(\d+)$/);
        const offset = match ? Number(match[1]) : 0;
        const end = match ? Number(match[2]) : verified.size - 1;
        if (
          range &&
          (!match ||
            !Number.isSafeInteger(offset) ||
            !Number.isSafeInteger(end) ||
            offset < 0 ||
            end < offset ||
            end >= verified.size)
        )
          return new Response(null, {
            status: 416,
            headers: { "Content-Range": `bytes */${verified.size}` },
          });
        const data = await env.BUCKET.get(
          `objects/${notebookId}/${object[1]}`,
          range ? { range: { offset, length: end - offset + 1 } } : undefined,
        );
        if (!data) return response({ error: "对象缺失" }, 404);
        return new Response(
          data.body as unknown as ReadableStream<Uint8Array>,
          {
            status: range ? 206 : 200,
            headers: {
              "Content-Type": "application/octet-stream",
              "Accept-Ranges": "bytes",
              ...(range
                ? { "Content-Range": `bytes ${offset}-${end}/${data.size}` }
                : {}),
              "Content-Length": String(range ? end - offset + 1 : data.size),
              "Cache-Control": "private,no-store",
            },
          },
        );
      }

      return response({ error: "接口不存在" }, 404);
    } catch (error) {
      return response(
        { error: error instanceof Error ? error.message : "请求失败" },
        400,
      );
    }
  },
};
