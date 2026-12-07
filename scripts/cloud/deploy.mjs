import { randomBytes } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
  chmodSync,
} from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawn } from "node:child_process";
import { parseArgs } from "node:util";
import { setTimeout } from "node:timers/promises";
import { redact } from "./config.mjs";
const repo = fileURLToPath(new URL("../../", import.meta.url));
export const managedDirectory = resolve(repo, ".cloudflare-acceptance");
export const productionDirectory = resolve(repo, ".cloudflare-production");
const locations = ["wnam", "enam", "weur", "eeur", "apac", "oc"];
const defaultName = (target) =>
  target === "acceptance" ? "anynote-acceptance" : "anynote";

export function parseDeploymentArgs(args) {
  const { values } = parseArgs({
    args: args.filter((arg) => arg !== "--"),
    options: {
      acceptance: { type: "boolean" },
      name: { type: "string" },
      location: { type: "string" },
      "d1-location": { type: "string" },
      "r2-location": { type: "string" },
      help: { type: "boolean", short: "h" },
    },
    allowPositionals: false,
  });
  return {
    target: values.acceptance ? "acceptance" : "production",
    name: values.name,
    d1Location: values["d1-location"] ?? values.location,
    r2Location: values["r2-location"] ?? values.location,
    help: values.help,
  };
}

function validateDeploymentOptions({ target, name, d1Location, r2Location }) {
  if (!["production", "acceptance"].includes(target))
    throw Error("部署目标必须是 production 或 acceptance");
  if (!/^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/.test(name))
    throw Error(
      "资源名称须为 3–63 位小写字母、数字或连字符，且不能以连字符开头或结尾。",
    );
  for (const [label, location] of [
    ["D1", d1Location],
    ["R2", r2Location],
  ])
    if (location !== undefined && !locations.includes(location))
      throw Error(`${label} 区域须为 ${locations.join("、")}`);
}

export function deploymentDirectory(
  { target = "production", name = defaultName(target) } = {},
  base = target === "acceptance" ? managedDirectory : productionDirectory,
) {
  validateDeploymentOptions({ target, name });
  const stateFile = resolve(base, "deployment.json");
  if (existsSync(stateFile)) {
    if (JSON.parse(readFileSync(stateFile, "utf8")).name === name) return base;
  } else if (name === defaultName(target)) return base;
  return resolve(base, "deployments", name);
}
export function privateJson(file, data) {
  writeFileSync(file, JSON.stringify(data, null, 2) + "\n", {
    mode: 0o600,
    flush: true,
  });
  chmodSync(file, 0o600);
}
export function managedCloudConfig(
  directory = deploymentDirectory({ target: "acceptance" }),
) {
  const stateFile = resolve(directory, "deployment.json"),
    secretsFile = resolve(directory, "secrets.json");
  if (!existsSync(stateFile) || !existsSync(secretsFile)) return null;
  const state = JSON.parse(readFileSync(stateFile, "utf8"));
  const secrets = JSON.parse(readFileSync(secretsFile, "utf8"));
  if (!state.endpoint || !secrets.APP_TOKEN) return null;
  return { endpoint: state.endpoint, token: secrets.APP_TOKEN };
}
export function parseJsonOutput(output) {
  const clean = output.replace(/\u001b\[[0-9;]*m/g, "").trim();
  for (let i = 0; i < clean.length; i++) {
    if (clean[i] !== "{" && clean[i] !== "[") continue;
    try {
      return JSON.parse(clean.slice(i));
    } catch {}
  }
  throw Error("Wrangler 未返回可解析的 JSON");
}
export async function wrangler(
  args,
  { directory = managedDirectory, secret = "", accountId } = {},
) {
  const cli = resolve(repo, "node_modules/wrangler/bin/wrangler.js");
  return new Promise((done, reject) => {
    const child = spawn(process.execPath, [cli, ...args], {
      cwd: directory,
      env: {
        ...process.env,
        ...(accountId ? { CLOUDFLARE_ACCOUNT_ID: accountId } : {}),
        WRANGLER_SEND_METRICS: "false",
        WRANGLER_LOG_PATH: resolve(directory, "wrangler.log"),
        CI: "true",
        NO_COLOR: "1",
      },
      stdio: ["pipe", "pipe", "pipe"],
    });
    let output = "";
    child.stdout.on("data", (bytes) => {
      output += bytes;
    });
    child.stderr.on("data", (bytes) => {
      output += bytes;
    });
    child.on("error", reject);
    child.on("close", (code) => {
      const safe = redact(
        { output },
        { ...process.env, ANYNOTE_CF_TOKEN: secret },
      ).output;
      code === 0
        ? done(safe)
        : reject(
            Error(
              "Wrangler " + args.slice(0, 3).join(" ") + " 失败：\n" + safe,
            ),
          );
    });
    child.stdin.end("y\n");
  });
}
export async function deployCloudflare({
  target = "production",
  name = defaultName(target),
  d1Location,
  r2Location,
  directory = deploymentDirectory({ target, name }),
  run = wrangler,
  onProgress = console.log,
} = {}) {
  validateDeploymentOptions({ target, name, d1Location, r2Location });
  mkdirSync(directory, { recursive: true, mode: 0o700 });
  const stateFile = resolve(directory, "deployment.json"),
    secretsFile = resolve(directory, "secrets.json"),
    configFile = resolve(directory, "wrangler.json");
  let state = existsSync(stateFile)
    ? JSON.parse(readFileSync(stateFile, "utf8"))
    : null;
  if (state && !existsSync(secretsFile))
    throw Error("部署凭据缺失：请恢复 secrets.json，拒绝自动更换 APP_TOKEN。");
  if (!state && existsSync(secretsFile))
    throw Error(
      "部署状态缺失：请恢复 deployment.json，拒绝将已有凭据绑定到未确认的资源。",
    );
  if (state) {
    const savedTarget =
      state.target ||
      (state.name?.startsWith("anynote-backup-acceptance-")
        ? "acceptance"
        : null);
    if (savedTarget !== target)
      throw Error("部署目录与目标不匹配，请分别使用正式和验收部署目录。");
    if (state.name !== name)
      throw Error("部署目录已属于另一资源名称，请使用对应名称的部署目录。");
  }
  const identity = parseJsonOutput(
    await run(["whoami", "--json"], { directory }),
  );
  const accounts = identity.accounts || [];
  const accountId =
    process.env.CLOUDFLARE_ACCOUNT_ID ||
    state?.accountId ||
    (accounts.length === 1 ? accounts[0].id : null);
  if (!accountId || !accounts.some((account) => account.id === accountId))
    throw Error(
      "请选择有授权的 Cloudflare 账号：设置 CLOUDFLARE_ACCOUNT_ID 后重试；单账号无需填写。",
    );
  if (state && state.accountId !== accountId)
    throw Error("已保存的部署属于另一账号，请切换回原 Cloudflare 账号。");
  state ||= {
    format: "anynote.cloudflare-deployment.v1",
    accountId,
    name,
    status: "creating",
  };
  state.target = target;
  state.d1Location = d1Location ?? state.d1Location;
  state.r2Location = r2Location ?? state.r2Location;
  privateJson(stateFile, state);
  let secrets;
  if (existsSync(secretsFile))
    secrets = JSON.parse(readFileSync(secretsFile, "utf8"));
  else {
    secrets = { APP_TOKEN: randomBytes(32).toString("hex") };
    privateJson(secretsFile, secrets);
  }
  if (!secrets.APP_TOKEN)
    throw Error("自动生成的 secrets.json 缺少 APP_TOKEN，拒绝部署。");
  const execute = (args) =>
    run(args, { directory, secret: secrets.APP_TOKEN, accountId });
  try {
    // Write only our generated config; source/production settings are not mutated.
    const config = {
      name: state.name,
      account_id: accountId,
      main: resolve(repo, "apps/cloudflare-backup/dist/src/index.js"),
      compatibility_date: "2026-10-02",
      migrations: [
        {
          tag: "maintenance-v1",
          new_sqlite_classes: ["MaintenanceCoordinator"],
        },
        { tag: "sync-v1", deleted_classes: ["MaintenanceCoordinator"] },
      ],
      workers_dev: true,
    };
    privateJson(configFile, config);
    onProgress("检查/创建 D1：" + state.name);
    let databases = parseJsonOutput(
      await execute(["d1", "list", "--json", "--config", configFile]),
    );
    let db = databases.find((db) => db.name === state.name);
    if (!db) {
      await execute([
        "d1",
        "create",
        state.name,
        ...(state.d1Location ? ["--location", state.d1Location] : []),
        "--config",
        configFile,
      ]);
      databases = parseJsonOutput(
        await execute(["d1", "list", "--json", "--config", configFile]),
      );
      db = databases.find((db) => db.name === state.name);
    } else onProgress("复用 D1：" + state.name + "（保留原区域）");
    if (!db?.uuid) throw Error("未找到同名 D1 数据库的 UUID");
    state.databaseId = db.uuid;
    privateJson(stateFile, state);
    onProgress("检查/创建 R2：" + state.name);
    const buckets = await execute([
      "r2",
      "bucket",
      "list",
      "--config",
      configFile,
    ]);
    const bucketExists = buckets
      .split(/\r?\n/)
      .some((line) => line.trim().match(/^name:\s*(.*)$/)?.[1] === state.name);
    if (!bucketExists)
      await execute([
        "r2",
        "bucket",
        "create",
        state.name,
        ...(state.r2Location ? ["--location", state.r2Location] : []),
        "--config",
        configFile,
      ]);
    else onProgress("复用 R2：" + state.name + "（保留原区域）");
    state.bucketName = state.name;
    privateJson(stateFile, state);
    config.d1_databases = [
      {
        binding: "DB",
        database_name: state.name,
        database_id: db.uuid,
        migrations_dir: resolve(repo, "apps/cloudflare-backup/migrations"),
      },
    ];
    config.r2_buckets = [{ binding: "BUCKET", bucket_name: state.name }];
    privateJson(configFile, config);
    onProgress("应用远程 D1 迁移");
    await execute([
      "d1",
      "migrations",
      "apply",
      "DB",
      "--remote",
      "--config",
      configFile,
    ]);
    onProgress("部署 Worker 并上传自动生成的 APP_TOKEN");
    const output = await execute([
      "deploy",
      "--config",
      configFile,
      "--secrets-file",
      secretsFile,
    ]);
    const endpoints =
      output.match(/https:\/\/[a-z0-9.-]+\.workers\.dev\b/gi) || [];
    state.endpoint = endpoints.find((url) =>
      new URL(url).hostname.startsWith(state.name + "."),
    );
    if (!state.endpoint)
      throw Error(
        "部署命令未返回此 Worker 的 workers.dev 地址，请检查账号 workers.dev 设置。",
      );
    state.status = "deployed";
    state.deployedAt = new Date().toISOString();
    delete state.error;
    privateJson(stateFile, state);
    onProgress("部署完成：" + state.endpoint);
    return { endpoint: state.endpoint, token: secrets.APP_TOKEN };
  } catch (error) {
    state.status = "failed";
    state.error = redact(
      { message: error.message },
      { ...process.env, ANYNOTE_CF_TOKEN: secrets.APP_TOKEN },
    ).message;
    privateJson(stateFile, state);
    throw Error(state.error);
  }
}

export async function verifyCloudflare(
  { endpoint, token },
  request = fetch,
  { wait = setTimeout, onRetry = () => {} } = {},
) {
  const get = async (path, authenticated) => {
    for (let attempt = 0; ; attempt++) {
      let response;
      try {
        response = await request(new URL(path, endpoint), {
          headers: authenticated ? { Authorization: `Bearer ${token}` } : {},
          signal: AbortSignal.timeout(15000),
          redirect: "error",
        });
      } catch (error) {
        if (attempt === 4) throw error;
      }
      if (
        response &&
        (attempt === 4 ||
          ![404, 429, 500, 502, 503, 504].includes(response.status))
      )
        return response;
      // A successful deploy can precede availability at the workers.dev edge.
      await response?.body?.cancel();
      const delayMs = 2000 * 2 ** attempt;
      onRetry({ path, status: response?.status, delayMs });
      await wait(delayMs);
    }
  };
  const unauthorized = await get("/v1/capabilities", false);
  if (unauthorized.status !== 401)
    throw Error(`Worker 鉴权检查失败：预期 401，收到 ${unauthorized.status}`);
  const capabilities = await get("/v1/capabilities", true);
  if (!capabilities.ok)
    throw Error(`Worker 能力检查失败：HTTP ${capabilities.status}`);
  const data = await capabilities.json();
  for (const capability of [
    "d1-records-v1",
    "record-sync-v1",
    "transfer-resume-v1",
    "browse-sync-v1",
  ])
    if (
      !Array.isArray(data.capabilities) ||
      !data.capabilities.includes(capability)
    )
      throw Error(`Worker 缺少能力：${capability}`);
  const notebooks = await get("/v1/notebooks", true);
  if (!notebooks.ok)
    throw Error(`Worker 同步列表检查失败：HTTP ${notebooks.status}`);
  const listing = await notebooks.json();
  if (!Array.isArray(listing.notebooks))
    throw Error("Worker 同步列表响应格式错误");
}
