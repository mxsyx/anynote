import type { WorkerEnv } from "@anynote/types/runtime.js";
export async function state(env: WorkerEnv, book: string) {
  await env.DB.prepare(
    "INSERT OR IGNORE INTO notebook_state(notebook_id) VALUES(?)",
  )
    .bind(book)
    .run();
  return (await env.DB.prepare(
    "SELECT * FROM notebook_state WHERE notebook_id=?",
  )
    .bind(book)
    .first())!;
}
export function gate(
  env: WorkerEnv,
  book: string,
  guardId: string,
  extra = "1",
  bindings: unknown[] = [],
) {
  return env.DB.prepare(
    `INSERT INTO transaction_guard SELECT ?,CASE WHEN EXISTS(SELECT 1 FROM notebook_state WHERE notebook_id=?) AND (${extra}) THEN 1 ELSE 0 END`,
  ).bind(guardId, book, ...bindings);
}
