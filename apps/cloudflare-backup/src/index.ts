import { missingObjects } from "./backup-objects.js";
import { syncRoutes, validateRecord } from "./sync.js";
import { dataStore } from "./data-store.js";
import { captureRoutes, captureAcknowledgments } from "./capture.js";
import { uploadSessions } from "./upload-sessions.js";
import { multipart } from "./multipart.js";
import {
  cloudObjectLimit,
  objectDescriptors as descriptors,
} from "@anynote/protocol/cloud-objects.js";
import type {
  SnapshotManifest,
  SqlRow,
  WorkerEnv,
} from "@anynote/types/runtime.js";
import { archived, touchStaging } from "./maintenance-history.js";
import { gate, maintenance, state, usable } from "./maintenance.js";

export { MaintenanceCoordinator } from "./maintenance-coordinator.js";

/** UUID format for version/lineage/device IDs. */
const uuid = /^[a-f0-9-]{36}$/i;

/** Maximum size of a single object. */
const objectLimit = cloudObjectLimit;

/**
 * Compute the SHA-256 hex digest of a byte sequence.
 *
 * @param bytes Source bytes to hash.
 * @returns Lowercase hex digest.
 */
const digest = async (bytes: BufferSource) =>
  Array.from(
    new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
    (b) => b.toString(16).padStart(2, "0"),
  ).join("");

/**
 * Build a JSON response that disables caching.
 *
 * @param body Response payload.
 * @param status HTTP status code (default 200).
 * @returns JSON response with `Cache-Control: no-store`.
 */
const response = (body: unknown, status = 200) =>
  Response.json(body, { status, headers: { "Cache-Control": "no-store" } });

/**
 * Read and parse the request body (capped at 5 MiB).
 *
 * @param request Incoming request.
 * @returns Parsed JSON payload.
 */
async function json(request: Request, limit = 5 * 1024 * 1024) {
  if (Number(request.headers.get("content-length")) > limit)
    throw Error("请求预算超限");
  const text = await request.text();
  if (new TextEncoder().encode(text).length > limit)
    throw Error("请求预算超限");
  return JSON.parse(text);
}

/**
 * Read and verify the record snapshot manifest of one generation from D1.
 *
 * @param env Worker environment bindings.
 * @param generation Generation row whose manifest is loaded.
 * @returns Verified manifest document.
 */
async function loadManifest(
  env: WorkerEnv,
  generation: SqlRow,
): Promise<SnapshotManifest> {
  const object = await dataStore(env).get(
    `manifests/${generation.notebook_id}/${generation.id}.json`,
  );
  if (!object) throw Error("manifest 缺失");
  const bytes = await object.arrayBuffer();
  if ((await digest(bytes)) !== generation.manifest_hash)
    throw Error("manifest 校验失败");
  return JSON.parse(new TextDecoder().decode(bytes));
}

// Cloudflare Worker: single-user notebook service (D1 records + R2 attachments).
export default {
  async fetch(request: Request, env: WorkerEnv) {
    try {
      if (!env.APP_TOKEN)
        return response({ error: "服务未配置 APP_TOKEN" }, 503);

      // Constant-time Bearer token comparison.
      const supplied = request.headers.get("Authorization") || "",
        expected = "Bearer " + env.APP_TOKEN;
      let mismatch = supplied.length ^ expected.length;
      for (let i = 0; i < expected.length; i++)
        mismatch |= (supplied.charCodeAt(i) || 0) ^ expected.charCodeAt(i);
      const captureResponse = await captureRoutes(request, env, mismatch === 0);
      if (captureResponse) return captureResponse;
      if (mismatch) return response({ error: "鉴权失败" }, 401);

      const synced = await syncRoutes(request, env);
      if (synced) return synced;

      const url = new URL(request.url),
        path = url.pathname;

      // Capability negotiation.
      if (path === "/v1/capabilities" && request.method === "GET")
        return response({
          protocolVersion: 1,
          schemaVersions: [5],
          capabilities: [
            "conditional-head",
            "writer-takeover",
            "retention-gc",
            "calendar-retention",
            "maintenance-lifecycle-v1",
            ...(env.MAINTENANCE ? ["maintenance-recovery-v1"] : []),
            "maintenance-admin-v1",
            "restore-pin",
            "d1-records-v1",
            "record-sync-v1",
            "transfer-resume-v1",
            "backup-discovery-v1",
            "backup-sets-v1",
            "capture-v1",
            "browse-snapshot-v1",
          ],
          objectMaxBytes: objectLimit,
        });

      // Cross-notebook/lineage version discovery (paginated).
      if (path === "/v1/backups" && request.method === "GET") {
        const raw = url.searchParams.get("cursor");
        if (raw && raw.length > 1000) throw Error("分页参数无效");
        const cursor = raw ? JSON.parse(raw) : null;
        if (
          cursor &&
          (typeof cursor.createdAt !== "string" ||
            cursor.createdAt.length > 100 ||
            !uuid.test(cursor.id))
        )
          throw Error("分页参数无效");
        const rows = (
          await env.DB.prepare(
            "SELECT g.* FROM generations g WHERE g.status='committed' AND NOT EXISTS(SELECT 1 FROM retired_generations r WHERE r.id=g.id) " +
              (cursor
                ? "AND (g.created_at<? OR (g.created_at=? AND g.id<?)) "
                : "") +
              "ORDER BY g.created_at DESC,g.id DESC LIMIT 11",
          )
            .bind(
              ...(cursor
                ? [cursor.createdAt, cursor.createdAt, cursor.id]
                : []),
            )
            .all()
        ).results;
        const backups = [],
          warnings = [];
        for (const row of rows.slice(0, 10)) {
          try {
            const m = await loadManifest(env, row);
            if (
              m.notebookId !== row.notebook_id ||
              m.generationId !== row.id ||
              m.lineageId !== row.lineage_id ||
              !Array.isArray(m.database?.records)
            )
              throw Error("版本身份不匹配");
            backups.push({
              id: row.id,
              notebookId: row.notebook_id,
              lineageId: row.lineage_id,
              name:
                typeof m.notebookName === "string"
                  ? m.notebookName.slice(0, 240)
                  : "Notebook " + row.notebook_id.slice(0, 8),
              createdAt: row.created_at,
              snapshotSeq: row.snapshot_seq,
              databaseBytes: m.database.size,
              backupSet: m.backupSet ?? null,
            });
          } catch {
            warnings.push("一个已提交版本无法读取或校验，已跳过：" + row.id);
          }
        }
        const last = rows[Math.min(rows.length, 10) - 1];
        return response({
          backups,
          warnings,
          cursor:
            rows.length > 10
              ? JSON.stringify({ createdAt: last.created_at, id: last.id })
              : null,
        });
      }

      const match = path.match(/^\/v1\/notebooks\/([a-f0-9-]{36})(.*)$/i);
      if (!match) return response({ error: "接口不存在" }, 404);
      const notebookId = match[1],
        tail = match[2];

      // Retention requests are serialized by the per-notebook maintenance coordinator.
      if (
        tail === "/retention/apply" &&
        request.method === "POST" &&
        env.MAINTENANCE
      )
        return await env.MAINTENANCE.get(
          env.MAINTENANCE.idFromName(notebookId),
        ).fetch(
          request as unknown as import("@cloudflare/workers-types").Request,
        );

      const managed = await maintenance(
        request,
        env,
        notebookId,
        tail,
        url,
        json,
      );
      if (managed) return managed;

      // Backup planning: validate protocol and writer, register a staging generation, and return missing objects.
      if (tail === "/backup/plan" && request.method === "POST") {
        const m = await json(request, 20 * 1024 * 1024);
        if (
          m.format !== "anynote.records" ||
          m.protocolVersion !== 1 ||
          m.schemaVersion !== 5 ||
          m.notebookId !== notebookId ||
          !uuid.test(m.generationId) ||
          !uuid.test(m.lineageId) ||
          !uuid.test(m.deviceId) ||
          typeof m.expectedHead !== "string" ||
          !Number.isInteger(m.writerEpoch) ||
          m.writerEpoch < 1 ||
          !Number.isInteger(m.snapshotSeq) ||
          m.snapshotSeq < 0 ||
          !uuid.test(m.sourceNotebookId)
        )
          throw Error("备份协议无效");
        if (m.backupSet !== undefined) {
          const set = m.backupSet;
          if (
            !set ||
            !uuid.test(set.id) ||
            typeof set.createdAt !== "string" ||
            !Number.isFinite(Date.parse(set.createdAt)) ||
            !Array.isArray(set.notebooks) ||
            set.notebooks.length < 1 ||
            set.notebooks.length > 1000 ||
            !set.notebooks.every(
              (id: unknown) => typeof id === "string" && uuid.test(id),
            ) ||
            new Set(set.notebooks).size !== set.notebooks.length ||
            !set.notebooks.includes(notebookId)
          )
            throw Error("备份批次无效");
        }
        descriptors(m);
        await env.DB.prepare(
          "INSERT OR IGNORE INTO branches(notebook_id,lineage_id,writer_id) VALUES(?,?,?)",
        )
          .bind(notebookId, m.lineageId, m.deviceId)
          .run();
        const branch = (await env.DB.prepare(
          "SELECT * FROM branches WHERE notebook_id=? AND lineage_id=?",
        )
          .bind(notebookId, m.lineageId)
          .first())!;
        if (
          branch.writer_id !== m.deviceId ||
          branch.writer_epoch !== m.writerEpoch
        )
          return response({ error: "WRITER_REVOKED" }, 409);

        // Fence admission across completed cleanup while allowing unrelated uploads
        // to update the reference revision without blocking other branches.
        const admissionState = await state(env, notebookId);
        if (admissionState.maintenance_id)
          return response({ error: "MAINTENANCE_IN_PROGRESS" }, 409);
        if (
          (await env.DB.prepare("SELECT id FROM retired_generations WHERE id=?")
            .bind(m.generationId)
            .first()) ||
          (await archived(env, notebookId, "retired", m.generationId))
        )
          return response({ error: "GENERATION_RETIRED" }, 409);
        const body = new TextEncoder().encode(JSON.stringify(m)),
          manifestHash = await digest(body);
        const prior = await env.DB.prepare(
          "SELECT * FROM generations WHERE id=?",
        )
          .bind(m.generationId)
          .first();
        if (prior && prior.manifest_hash !== manifestHash)
          return response({ error: "IDEMPOTENCY_CONFLICT" }, 409);
        if (!prior && branch.head !== m.expectedHead)
          return response({ error: "HEAD_CONFLICT" }, 409);
        if (!prior) {
          const count = await env.DB.prepare(
            "SELECT count(*) AS count FROM generations WHERE notebook_id=?",
          )
            .bind(notebookId)
            .first();
          if (count!.count >= 2000)
            return response(
              { error: "版本身份达到 2000 条预算，请先手动预览清理" },
              409,
            );
        }
        await dataStore(env).put(
          `manifests/${notebookId}/${m.generationId}.json`,
          body,
        );
        const admission = crypto.randomUUID();
        try {
          await env.DB.batch([
            gate(
              env,
              notebookId,
              admission,
              "EXISTS(SELECT 1 FROM branches WHERE notebook_id=? AND lineage_id=? AND writer_id=? AND writer_epoch=?) AND NOT EXISTS(SELECT 1 FROM retired_generations WHERE id=?) AND EXISTS(SELECT 1 FROM notebook_state WHERE notebook_id=? AND maintenance_epoch=?) AND (EXISTS(SELECT 1 FROM generations WHERE id=?) OR (SELECT count(*) FROM generations WHERE notebook_id=?)<2000)",
              [
                notebookId,
                m.lineageId,
                m.deviceId,
                m.writerEpoch,
                m.generationId,
                notebookId,
                admissionState.maintenance_epoch,
                m.generationId,
                notebookId,
              ],
            ),
            env.DB.prepare(
              "INSERT OR IGNORE INTO generations VALUES(?,?,?,'staging',?,?,?,?,?,?)",
            ).bind(
              m.generationId,
              notebookId,
              m.lineageId,
              m.expectedHead,
              m.deviceId,
              m.writerEpoch,
              m.snapshotSeq,
              manifestHash,
              m.createdAt,
            ),
            env.DB.prepare(
              "INSERT INTO generation_activity SELECT id,? FROM generations WHERE id=? AND status='staging' ON CONFLICT(id) DO UPDATE SET touched_at=excluded.touched_at",
            ).bind(Date.now(), m.generationId),
            env.DB.prepare(
              "UPDATE notebook_state SET revision=revision+1 WHERE notebook_id=?",
            ).bind(notebookId),
            env.DB.prepare("DELETE FROM transaction_guard WHERE id=?").bind(
              admission,
            ),
          ]);
        } catch {
          return response({ error: "WRITER_REVOKED_OR_MAINTENANCE" }, 409);
        }
        const missing = await missingObjects(env, notebookId, m);
        return response({
          generationId: m.generationId,
          missing,
          status: prior?.status || "staging",
        });
      }

      // Validate bytes, store notebook records in D1 and attachment bytes in R2.
      const upload = tail.match(
        /^\/backup\/([a-f0-9-]{36})\/objects\/([a-f0-9]{64})(?:\/multipart(?:\/([^/]+)(?:\/(\d+))?)?)?$/,
      );
      if (upload && ["PUT", "POST", "DELETE"].includes(request.method)) {
        const generation = await env.DB.prepare(
          "SELECT * FROM generations WHERE id=? AND notebook_id=?",
        )
          .bind(upload[1], notebookId)
          .first();
        if (!generation || generation.status !== "staging")
          throw Error("上传 grant 不存在或已提交");
        if (!(await usable(env, generation)))
          return response({ error: "GENERATION_RETIRED" }, 409);
        const owner = await env.DB.prepare(
          "SELECT * FROM branches WHERE notebook_id=? AND lineage_id=?",
        )
          .bind(notebookId, generation.lineage_id)
          .first();
        if (
          !owner ||
          owner.writer_id !== generation.writer_id ||
          owner.writer_epoch !== generation.writer_epoch
        )
          return response({ error: "WRITER_REVOKED" }, 409);
        if ((await state(env, notebookId)).maintenance_id)
          return response({ error: "MAINTENANCE_IN_PROGRESS" }, 409);
        await touchStaging(env, generation.id, notebookId);
        const manifest = await loadManifest(env, generation),
          object = descriptors(manifest).get(upload[2]);
        if (!object) throw Error("对象未获得此版本授权");
        if (tail.includes("/multipart")) {
          if (object.size <= objectLimit) throw Error("小对象不需要分段上传");
          const result = await multipart(
            request,
            env.BUCKET,
            `objects/${notebookId}/${upload[2]}`,
            `staging/${notebookId}/${upload[1]}/${upload[2]}`,
            object,
            upload[3] ? decodeURIComponent(upload[3]) : undefined,
            upload[4] ? Number(upload[4]) : undefined,
            uploadSessions(env, notebookId, upload[1]),
          );
          if ("verified" in result && result.verified)
            await env.DB.prepare(
              "INSERT INTO asset_catalog VALUES(?,?,?,1) ON CONFLICT(notebook_id,hash) DO UPDATE SET size=excluded.size,verified=1",
            )
              .bind(notebookId, upload[2], object.size)
              .run();
          return response(result);
        }
        if (request.method !== "PUT") throw Error("上传方法无效");
        if (Number(request.headers.get("content-length")) > objectLimit)
          throw Error("对象超过20MB");
        const bytes = await request.arrayBuffer();
        if (
          bytes.byteLength !== object.size ||
          bytes.byteLength > objectLimit ||
          (await digest(bytes)) !== upload[2]
        )
          throw Error("对象 SHA-256 校验失败");
        const record = manifest.database.records.find(
          (r) => r.sha256 === upload[2],
        );
        if (record) {
          const value = JSON.parse(
            new TextDecoder("utf-8", { fatal: true }).decode(bytes),
          );
          if (
            value.table !== record.table ||
            value.key !== record.key ||
            value.row == null
          )
            throw Error("RECORD_IDENTITY");
          validateRecord(
            manifest.sourceNotebookId,
            value.table,
            value.key,
            value.row,
          );
        }
        if (manifest.assets.some((a) => a.sha256 === upload[2]))
          await env.BUCKET.put(`objects/${notebookId}/${upload[2]}`, bytes);
        else
          await dataStore(env).put(`objects/${notebookId}/${upload[2]}`, bytes);
        await env.DB.prepare(
          "INSERT INTO asset_catalog VALUES(?,?,?,1) ON CONFLICT(notebook_id,hash) DO UPDATE SET size=excluded.size,verified=1",
        )
          .bind(notebookId, upload[2], bytes.byteLength)
          .run();
        return response({ verified: true });
      }

      // Commit: verify object completeness, compute the entity delta, and atomically publish the branch head via CAS.
      const commit = tail.match(/^\/backup\/([a-f0-9-]{36})\/commit$/);
      if (commit && request.method === "POST") {
        const generation = await env.DB.prepare(
          "SELECT * FROM generations WHERE id=? AND notebook_id=?",
        )
          .bind(commit[1], notebookId)
          .first();
        if (!generation) throw Error("版本不存在");
        if (!(await usable(env, generation)))
          return response({ error: "GENERATION_RETIRED" }, 409);
        if (generation.status === "committed")
          return response({
            generationId: generation.id,
            snapshotSeq: generation.snapshot_seq,
          });
        const expected = await json(request);
        if (
          expected.expectedHead !== generation.expected_head ||
          expected.writerEpoch !== generation.writer_epoch
        )
          return response({ error: "HEAD_CONFLICT" }, 409);
        const m = await loadManifest(env, generation);
        if ((await missingObjects(env, notebookId, m)).length)
          return response({ error: "ASSET_MISSING" }, 409);
        const captureAcks = await captureAcknowledgments(env, m);
        // Each committed manifest references a complete set of immutable D1 records.
        try {
          await env.DB.batch([
            env.DB.prepare(
              "INSERT INTO transaction_guard SELECT ?,CASE WHEN EXISTS(SELECT 1 FROM branches WHERE notebook_id=? AND lineage_id=? AND head=? AND writer_id=? AND writer_epoch=?) AND EXISTS(SELECT 1 FROM notebook_state WHERE notebook_id=? AND maintenance_id IS NULL) AND NOT EXISTS(SELECT 1 FROM retired_generations WHERE id=?) AND EXISTS(SELECT 1 FROM generations WHERE id=? AND status='staging') THEN 1 ELSE 0 END",
            ).bind(
              generation.id,
              notebookId,
              generation.lineage_id,
              generation.expected_head,
              generation.writer_id,
              generation.writer_epoch,
              notebookId,
              generation.id,
              generation.id,
            ),
            env.DB.prepare(
              "UPDATE branches SET head=? WHERE notebook_id=? AND lineage_id=?",
            ).bind(generation.id, notebookId, generation.lineage_id),
            env.DB.prepare(
              "UPDATE generations SET status='committed' WHERE id=?",
            ).bind(generation.id),
            ...captureAcks,
            env.DB.prepare(
              "UPDATE notebook_state SET revision=revision+1 WHERE notebook_id=?",
            ).bind(notebookId),
            env.DB.prepare("DELETE FROM generation_activity WHERE id=?").bind(
              generation.id,
            ),
            env.DB.prepare("DELETE FROM transaction_guard WHERE id=?").bind(
              generation.id,
            ),
          ]);
        } catch {
          return response({ error: "HEAD_CONFLICT" }, 409);
        }
        return response({
          generationId: generation.id,
          snapshotSeq: generation.snapshot_seq,
        });
      }

      // List committed versions of a branch.
      if (tail === "/backups" && request.method === "GET") {
        const lineage = url.searchParams.get("lineageId");
        if (!uuid.test(lineage || "")) throw Error("lineageId 无效");
        const rows = await env.DB.prepare(
          "SELECT id,created_at AS createdAt,snapshot_seq AS snapshotSeq FROM generations WHERE notebook_id=? AND lineage_id=? AND status='committed' AND NOT EXISTS(SELECT 1 FROM retired_generations r WHERE r.id=generations.id) ORDER BY created_at DESC LIMIT 100",
        )
          .bind(notebookId, lineage)
          .all();
        return response({ items: rows.results });
      }

      // Read the manifest of a committed version.
      const manifest = tail.match(/^\/backups\/([a-f0-9-]{36})\/manifest$/);
      if (manifest && request.method === "GET") {
        const generation = await env.DB.prepare(
          "SELECT * FROM generations WHERE notebook_id=? AND id=? AND status='committed'",
        )
          .bind(notebookId, manifest[1])
          .first();
        if (!generation || !(await usable(env, generation)))
          return response({ error: "版本未提交" }, 404);
        return response(await loadManifest(env, generation));
      }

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
        const data = await dataStore(env).get(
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

      // Query one generation's status (to confirm after a lost commit response).
      const status = tail.match(/^\/backup\/([a-f0-9-]{36})$/);
      if (status && request.method === "GET") {
        const generation = await env.DB.prepare(
          "SELECT id,status,snapshot_seq AS snapshotSeq FROM generations WHERE id=? AND notebook_id=?",
        )
          .bind(status[1], notebookId)
          .first();
        return generation && (await usable(env, generation))
          ? response(generation)
          : response({ error: "版本不存在" }, 404);
      }
      return response({ error: "接口不存在" }, 404);
    } catch (e: any) {
      return response({ error: e.message || "请求失败" }, 400);
    }
  },
};
