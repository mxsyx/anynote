import type {
  D1Database,
  D1PreparedStatement,
  R2Bucket,
  DurableObjectNamespace,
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
  MAINTENANCE?: DurableObjectNamespace;
}

/** One content chunk of a large file. */
export interface FileChunk {
  sha256: string;
  size: number;
  key?: string;
}

/** Manifest of an ordered, self-contained SQLite snapshot. */
export interface SnapshotManifest {
  backupSet?: {
    id: string;
    createdAt: string;
    notebooks: string[];
  };
  browse?: {
    version: 1;
    objects: { path: string; hash: string; size: number }[];
  };
  captureAcks?: { hash: string; size: number };
  notebookName?: string;
  format: string;
  protocolVersion: number;
  schemaVersion: number;
  notebookId: string;
  snapshotSeq: number;
  createdAt: string;
  sourceNotebookId: string;
  database: {
    chunkSize: number;
    size: number;
    sha256: string;
    chunks: FileChunk[];
  };
  assets: { path: string; size: number; sha256: string; mimeType?: string }[];
  generationId?: string;
  lineageId?: string;
  deviceId?: string;
  expectedHead?: string;
  writerEpoch?: number;
}
