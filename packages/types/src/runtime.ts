import type {
  D1Database,
  D1PreparedStatement,
  R2Bucket,
} from "@cloudflare/workers-types";

export type SqlRow = Record<string, any>;

/** Cloudflare D1 statement interface (with row generics). */
export interface WorkerStatement
  extends Omit<D1PreparedStatement, "bind" | "first" | "all"> {
  bind(...values: unknown[]): WorkerStatement;
  first<T = SqlRow>(column?: string): Promise<T | null>;
  all<T = SqlRow>(): Promise<{ results: T[]; success: boolean; meta: unknown }>;
}

/** Environment bindings for a Cloudflare Worker. */
export interface WorkerEnv {
  APP_TOKEN: string;
  DB: Omit<D1Database, "prepare" | "batch"> & {
    prepare(sql: string): WorkerStatement;
    batch(statements: WorkerStatement[]): Promise<unknown[]>;
  };
  BUCKET: R2Bucket;
}
