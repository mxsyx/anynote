CREATE TABLE asset_catalog(notebook_id TEXT NOT NULL,hash TEXT NOT NULL,size INTEGER NOT NULL,verified INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(notebook_id,hash));
CREATE TABLE transaction_guard(id TEXT PRIMARY KEY,ok INTEGER NOT NULL CHECK(ok=1));

CREATE TABLE notebook_state(notebook_id TEXT PRIMARY KEY,revision INTEGER NOT NULL DEFAULT 0);

CREATE TABLE multipart_sessions (
  upload_id TEXT PRIMARY KEY,
  notebook_id TEXT NOT NULL,
  generation_id TEXT NOT NULL,
  object_key TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE INDEX multipart_sessions_book ON multipart_sessions(notebook_id, generation_id);

CREATE TABLE capture_devices(id TEXT PRIMARY KEY,token_hash TEXT NOT NULL UNIQUE,notebook_id TEXT NOT NULL,lineage_id TEXT NOT NULL,expires_at INTEGER NOT NULL,revoked INTEGER NOT NULL DEFAULT 0);
CREATE TABLE capture_pairings(code_hash TEXT PRIMARY KEY,notebook_id TEXT NOT NULL,lineage_id TEXT NOT NULL,expires_at INTEGER NOT NULL);
CREATE TABLE captures(id TEXT PRIMARY KEY,owner_id TEXT NOT NULL,notebook_id TEXT NOT NULL,lineage_id TEXT NOT NULL,parent_id TEXT,observed_generation TEXT NOT NULL,target_version INTEGER NOT NULL DEFAULT 1,digest TEXT NOT NULL,manifest_json TEXT NOT NULL,status TEXT NOT NULL DEFAULT 'uploading',created_at INTEGER NOT NULL,claim_id TEXT,claim_until INTEGER NOT NULL DEFAULT 0,note_id TEXT,applied_seq INTEGER,cleared INTEGER NOT NULL DEFAULT 0);
CREATE INDEX captures_queue ON captures(notebook_id,lineage_id,status,created_at);
CREATE TABLE capture_objects(capture_id TEXT NOT NULL,hash TEXT NOT NULL,size INTEGER NOT NULL,PRIMARY KEY(capture_id,hash));

CREATE TABLE data_objects(key TEXT NOT NULL,part INTEGER NOT NULL,body BLOB NOT NULL,size INTEGER NOT NULL,etag TEXT NOT NULL,uploaded INTEGER NOT NULL,PRIMARY KEY(key,part));
CREATE TABLE sync_records(notebook_id TEXT NOT NULL,table_name TEXT NOT NULL,record_key TEXT NOT NULL,version INTEGER NOT NULL,row_json TEXT,PRIMARY KEY(notebook_id,table_name,record_key));
CREATE TABLE sync_changes(seq INTEGER PRIMARY KEY AUTOINCREMENT,notebook_id TEXT NOT NULL,table_name TEXT NOT NULL,record_key TEXT NOT NULL,version INTEGER NOT NULL,row_json TEXT);
CREATE INDEX sync_changes_book ON sync_changes(notebook_id,seq);
CREATE TABLE sync_runs(notebook_id TEXT NOT NULL,id TEXT NOT NULL,status TEXT NOT NULL DEFAULT 'staging',count INTEGER NOT NULL,PRIMARY KEY(notebook_id,id));
CREATE TABLE sync_mutations(notebook_id TEXT NOT NULL,run_id TEXT NOT NULL,position INTEGER NOT NULL,table_name TEXT NOT NULL,record_key TEXT NOT NULL,base_version INTEGER NOT NULL,row_json TEXT,PRIMARY KEY(notebook_id,run_id,position),UNIQUE(notebook_id,run_id,table_name,record_key));
