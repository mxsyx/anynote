# Anynote Self-hosted Cloud Service

English | [简体中文](README.zh-CN.md) | [Project overview](../../README.md)

Provides bidirectional record synchronization and browser capture for Anynote. Each deployment is for personal use: D1 stores notes, bodies, revisions, folders, asset metadata, and the change log tracked by sync cursors; a private R2 bucket stores only attachment bytes, such as images, PDFs, and whiteboards. Local storage continues to use SQLite. The cloud no longer stores SQLite files or database chunks.

## First Deployment

Prerequisites:

- A Cloudflare account with [R2 enabled](https://developers.cloudflare.com/r2/get-started/); complete the subscription and payment setup requested by the dashboard.
- Node.js 24 or later and the pnpm version specified by `packageManager` in the root `package.json`.
- Download or clone this repository and enter its root directory. Deploying only the Worker does not require Rust or a desktop build.

Run:

```sh
pnpm install --frozen-lockfile
pnpm exec wrangler login
pnpm run cloud:deploy
```

If you have access to multiple Cloudflare accounts, select the target account before deploying:

```sh
export CLOUDFLARE_ACCOUNT_ID=your-account-id
pnpm run cloud:deploy
```

Automated environments can use `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` instead of browser login. Management credentials must allow Worker deployment, secret writes, and D1 and R2 resource management in the target account; see [Cloudflare authorization](https://developers.cloudflare.com/workers/authorization/). Do not enter management credentials in Anynote.

The script builds the Worker and uses `anynote` as the shared Worker, D1, and R2 name by default. It reuses D1 and R2 resources with that name in the same account, creating them if missing; a Worker with that name is updated. It then applies D1 schema migrations and uploads `APP_TOKEN`. You do not need to edit the source `wrangler.jsonc` or set `ANYNOTE_CF_ENDPOINT` / `ANYNOTE_CF_TOKEN` beforehand.

You can choose a name and location hints for new resources:

```sh
# Default name: anynote; prefer Asia-Pacific for both D1 and R2
pnpm run cloud:deploy --location apac

# Custom shared name for the Worker, D1, and R2
pnpm run cloud:deploy --name my-anynote --location apac

# Separate hints take precedence over --location
pnpm run cloud:deploy --name my-anynote --d1-location apac --r2-location weur

pnpm run cloud:deploy --help
```

Names must contain 3–63 lowercase letters, digits, or hyphens, and cannot start or end with a hyphen. Different Cloudflare accounts can use the same name.

| Location argument | Preferred location              |
| ----------------- | ------------------------------- |
| `apac`            | Asia-Pacific                    |
| `wnam` / `enam`   | Western / Eastern North America |
| `weur` / `eeur`   | Western / Eastern Europe        |
| `oc`              | Oceania                         |

Location arguments are creation-time preferences, not guarantees of physical placement. Existing resources with the same name are reused and retain their locations; changing arguments does not move or recreate them. If omitted, previously saved creation preferences are used; on the first deployment without a hint, Cloudflare chooses the location. See [D1 locations](https://developers.cloudflare.com/d1/configuration/data-location/) and [R2 locations](https://developers.cloudflare.com/r2/reference/data-location/).

On completion, the terminal prints the HTTPS service URL and credential file path. The default URL uses `workers.dev`. If workers.dev is not enabled for your account, configure its subdomain in the Cloudflare Workers dashboard and retry.

1. Open the printed `secrets.json` path locally and copy `APP_TOKEN`; the default deployment uses `.cloudflare-production/secrets.json`.
2. Enter the service URL and access token in Anynote's cloud sync settings.
3. Sync a notebook with attachments, then sync on another device and check its contents and attachments.

The deployment command checks that requests without a token are rejected, protocol capabilities match, and the synchronized notebook list is readable. These checks do not write note data and do not replace actual bidirectional sync validation. If deployment reports that the Worker was deployed but service checks failed, inspect the network and Worker logs, then rerun the deployment command.

## Preserve Deployment State

Production deployment state is stored in the Git-ignored `.cloudflare-production/` directory. The default name uses that directory directly; custom names use `deployments/<name>/` subdirectories. Each deployment stores:

| File              | Purpose                                                                                     |
| ----------------- | ------------------------------------------------------------------------------------------- |
| `deployment.json` | Cloudflare account, resource names, D1 UUID, creation location preferences, and service URL |
| `secrets.json`    | The client `APP_TOKEN`; the script does not print its value                                 |
| `wrangler.json`   | Generated deployment configuration, regenerated on each deployment                          |

Back up the entire directory securely. After changing computers or cloning the repository again, restore it to the repository root before deploying. Without local state, resources with the same name in the same account are still reused, but a new token is generated and replaces the Worker's `APP_TOKEN`; existing clients must update their tokens. This directory contains deployment information, not a copy of cloud note data.

Older deployments with a randomly generated name and state saved directly in the root state directory can keep using that directory and token by passing `--name <original-name>`. Running without a name deploys `anynote` and saves state in `deployments/anynote/`, leaving the old directory intact. Use the actual path printed by the command.

`APP_TOKEN` is a separate application token, not a Cloudflare management credential. Do not commit credential files to Git, store them in notebooks, or attach them to issue reports. If an existing deployment is missing a state or credential file, the script stops. Restore the file from backup; do not delete remaining files to bypass the check.

## Upgrades

Keep `.cloudflare-production/`, read the target release notes, and back up important notes before updating to the target release. Then run from the repository root:

```sh
pnpm install --frozen-lockfile
pnpm run cloud:deploy
```

For a custom deployment, keep passing the same `--name`. The script uses the saved account and token, looks up and reuses resources with the same name, applies new database migrations, and then deploys the Worker. Retry failures with the same command. Missing resources are recreated, but deleted data is not restored. Only `migrations/0001.sql` is retained. It initializes a fresh database with the final schema, including service-wide capture authorization; it does not upgrade existing schemas. Deploy matching Worker, desktop, and extension versions against a database initialized with this schema. Updating only the Worker does not change existing tables.

Use matching Worker and client versions. Check actual bidirectional synchronization again after deployment. Rolling back Worker code does not undo database migrations; roll back code only after confirming that the new schema is compatible with the old code.

## Tokens and Maintenance

**Reset the access token:** Generate a random token of at least 32 bytes in your local password manager, update `APP_TOKEN` in the deployment's `secrets.json`, and rerun the deployment command. Custom deployments must keep the same `--name`. After deployment, update the tokens in the desktop app and browser extension and refresh your secure backup. Changes made only to the secret in the Cloudflare dashboard are overwritten by the local file on the next deployment.

**Attachments and change logs:** Sync changes and deletion markers are not automatically compacted, to support devices that remain offline for long periods. Keep the R2 bucket private and do not configure expiration rules that delete permanent attachments. Lifecycle cleanup may be used for incomplete multipart uploads.

**Costs and health:** Check Worker errors and resource usage in the Cloudflare dashboard. Costs depend on requests, compute, database operations, and object storage usage. Free open-source software does not mean cloud resources are always free. Consult the official [Workers](https://developers.cloudflare.com/workers/platform/pricing/), [D1](https://developers.cloudflare.com/d1/platform/pricing/), and [R2](https://developers.cloudflare.com/r2/pricing/) pricing pages.

**Decommissioning and deletion:** First restore or export data you want to keep and stop clients from using the service URL. In the Cloudflare dashboard, use the names in `deployment.json` to delete the Worker, associated maintenance Durable Object resources, and D1 database, then empty and delete the R2 bucket. Remove the local deployment directory only after confirming that cloud resources are deleted. Deleting only the Worker or local directory does not delete D1/R2 data or stop storage charges.

## Development Acceptance Environment

Use a separate command for development and failure acceptance testing:

```sh
pnpm run cloud:deploy:acceptance
```

This command defaults to `anynote-acceptance`, stores state in `.cloudflare-acceptance/`, and supports name and location arguments. Rust real-cloud acceptance tests read the local `anynote-acceptance` configuration by default and must be run separately. For a custom acceptance deployment, explicitly configure the test driver with `ANYNOTE_CF_ENDPOINT` / `ANYNOTE_CF_TOKEN`. Do not point fault injection or cleanup tests at production data. Do not use the same resource name for production and acceptance in the same account: resources with the same name are reused, and separate local directories do not isolate them. Update older acceptance resources with `cloud:deploy:acceptance --name <original-name>`.

## Manual Deployment

To manage configuration yourself, create a separate D1 database and private R2 bucket in Cloudflare. Set the account, Worker name, database UUID, and bucket name in `apps/cloudflare-sync/wrangler.jsonc`, preserving the `DB` and `BUCKET` bindings and migration history. Run from the repository root:

```sh
pnpm run build:worker
pnpm exec wrangler d1 migrations apply DB --remote --config apps/cloudflare-sync/wrangler.jsonc
pnpm exec wrangler secret put APP_TOKEN --config apps/cloudflare-sync/wrangler.jsonc
pnpm exec wrangler deploy --config apps/cloudflare-sync/wrangler.jsonc
```

Continue using the same manual configuration for upgrades. To switch to automated deployment, ensure that the Worker, D1, and R2 share one name, then run `pnpm run cloud:deploy --name <name>`. The script reuses resources with that name and updates the Worker using locally generated configuration and a token. The script does not manage manual settings such as custom domains or jurisdiction.

## Synchronization and Conflicts

The cloud provides only bidirectional record synchronization (`record-sync-v1`), with no separate backup, restore, or single-writer path. D1 stores note bodies, revisions, and changes; R2 stores only attachments. Sync discovers remote notebooks and preserves their UUIDs. Local records, baselines, and remote records undergo a three-way comparison, and only changes are submitted. Versions, foreign keys, and folder cycles are validated atomically in a D1 batch. Local cursors are committed with the apply transaction, and edits made during transfer are not silently overwritten.

The desktop sync history uses this device's persisted task history to show times, status, details, and conflict actions. These entries are not restore points; local backup remains a separate feature.

Conflicts are handled per notebook, with three choices:

- **Keep local:** Use local versions of conflicting records.
- **Use cloud:** Use cloud versions of conflicting records.
- **Keep both:** Preserve the complete local notebook as an independent copy, use cloud versions for conflicting records in the original notebook, then sync both notebooks.

Non-conflicting changes continue to sync in both directions. Choices are tied to the reviewed versions on both sides; changes on either side require another review. If a sync commit response is lost, retries check decisions already committed to avoid overwriting in the opposite direction. Copies use stable identities to avoid duplicates on retries. Sync is currently triggered by the user, with no background polling or real-time push.

Each record is limited to 1 MiB and each control request to 5 MiB; the client stages mutations in batches of 40 records / 2 MiB. Large attachments use 32 MiB multipart uploads and 16 MiB resumable downloads. There is no multi-tenancy or end-to-end encryption.

The browser extension uses `browse-sync-v1` to read current synchronized records, without a separate backup publication step. Capture receipts are acknowledged with the note sync commit; only synchronized capture copies can be cleaned up.

Use matching Worker, desktop, and browser extension versions. `0001.sql` is the only D1 migration and directly creates the final tables and indexes for sync, capture, and attachment storage. It contains no incremental schema changes or historical data conversion. The `sync-v1` Durable Object migration in the configuration retires the old backup maintenance coordinator.

Trash supports deleting an individual item permanently and emptying the entire trash. This removes nodes, content revisions, annotations, search entries, and associated references from the current notebook. Exclusive resource metadata is removed while shared resources remain. The next successful sync applies the same deletion to the cloud and other devices. The server keeps content-free tombstones for offline replicas and redacts older change-feed entries for deleted records. Concurrent deletion and editing are resolved as a complete related subtree, preserving referential integrity.

Permanent deletion requires the server capability `record-purge-v1`; older servers require an upgrade before these changes can sync. Attachment downloads return 404 after the asset record is removed. Existing backups, exports, local transfer caches, and unreferenced attachment bytes in R2 are outside this operation: it is not secure erasure or storage reclamation.

### Notes and Sync API

These endpoints require `Authorization: Bearer <APP_TOKEN>` and are intended only for your own trusted clients. The browser extension continues to use restricted capture credentials.

| Method and path                                   | Behavior                                                                                                      |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `GET /v1/notebooks?after=…`                       | Discover synchronized notebooks with pagination                                                               |
| `GET /v1/notebooks/:book/notes?after=…`           | List non-deleted notes with pagination                                                                        |
| `POST /v1/notebooks/:book/notes`                  | Create a Markdown note; accepts `title`, `body`, `parentId`, and `sortKey`                                    |
| `GET /v1/notebooks/:book/notes/:id`               | Read a note and its body; includes an `ETag`                                                                  |
| `PATCH /v1/notebooks/:book/notes/:id`             | Update individual fields; requires `If-Match`; changing the body creates a revision                           |
| `DELETE /v1/notebooks/:book/notes/:id`            | Move to trash; requires `If-Match`                                                                            |
| `GET /v1/notebooks/:book/records/:table[/:key]`   | Query individual records; `:key` is a URL-encoded JSON primary-key array; lists paginate with `after`         |
| `PUT /v1/notebooks/:book/records/:table/:key`     | `{baseVersion,row}`; use base version 0 for a new record                                                      |
| `DELETE /v1/notebooks/:book/records/:table/:key`  | `{baseVersion}`; create a deletion marker; references cause the entire batch to be rejected                   |
| `GET /v1/notebooks/:book/changes?after=0&until=…` | Return `changes/cursor/until/more`; keep `until` fixed on subsequent pages                                    |
| `POST /v1/notebooks/:book/sync/:run`              | `{count}`; create an atomic sync batch                                                                        |
| `PUT /v1/notebooks/:book/sync/:run/mutations`     | `{mutations:[{position,table,key,baseVersion,row}]}`; `row:null` means deletion                               |
| `POST /v1/notebooks/:book/sync/:run/commit`       | Publish atomically when complete and conflict-free; repeated commits of the same run are idempotent           |
| `DELETE /v1/notebooks/:book/sync/:run`            | Abandon an uncommitted batch; does not undo committed changes                                                 |
| `PUT /v1/notebooks/:book/assets/:hash?size=…`     | Upload an attachment to R2 after SHA-256 validation; large attachments use this path's `/multipart` endpoints |

For the initial import, upload attachments first, then submit notebook metadata and related records in a sync batch. Do not submit note data separately when its referenced objects are missing. The server accepts only fixed tables and fields, not arbitrary SQL.

Local validation includes `pnpm run build:worker`, `pnpm exec vitest run tests/cloud-sync.test.mjs`, and `node scripts/test-record-sync.mjs` (build the `cloud_probe` example first). The latter runs two actual Rust clients against a local Worker, covering bidirectional sync, attachments, cloud CRUD, deletion, conflicts, and retries after lost responses. This is not Cloudflare production acceptance.

### Verification

Run `pnpm run test:retained` locally to cover two-client Rust sync, conflict choices, lost responses, attachments, and capture receipts. Run `cargo test --locked -p anynote-desktop --features ui-tests --test management_ui` to validate the desktop management interface.

After explicitly setting `ANYNOTE_CF_ENDPOINT` and `ANYNOTE_CF_TOKEN` for a separate acceptance service, run `node scripts/rust-cloud-reference.mjs --real-cloud`. This creates new acceptance notebooks without changing existing notebooks; evidence is written to `tmp/cloud-acceptance/`.
