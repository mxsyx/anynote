import { test } from "vitest";
import assert from "node:assert/strict";
import {
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  existsSync,
  mkdirSync,
} from "node:fs";
import { join, resolve } from "node:path";
import {
  deployCloudflare,
  deploymentDirectory,
  parseDeploymentArgs,
  managedCloudConfig,
  parseJsonOutput,
  privateJson,
  verifyCloudflare,
} from "../scripts/cloud/deploy.mjs";
function temporaryDeployment(t) {
  const root = resolve("tmp/cloud-deploy-tests");
  mkdirSync(root, { recursive: true });
  const directory = mkdtempSync(join(root, "deployment-"));
  t.onTestFinished(() => rmSync(directory, { recursive: true, force: true }));
  return directory;
}

test.for([
  { args: [], d1: undefined, r2: undefined },
  { args: ["--location", "apac"], d1: "apac", r2: "apac" },
  {
    args: ["--", "--name=my-notes", "--location=apac", "--r2-location=weur"],
    name: "my-notes",
    d1: "apac",
    r2: "weur",
  },
  {
    args: [
      "--name",
      "anynote-private",
      "--d1-location",
      "enam",
      "--r2-location",
      "wnam",
    ],
    name: "anynote-private",
    d1: "enam",
    r2: "wnam",
  },
])(
  "deployment options reach resource creation: $args",
  async ({ args, name = "anynote", d1, r2 }, t) => {
    const directory = temporaryDeployment(t);
    const calls = [];
    let databaseExists = false;
    const run = async (command) => {
      calls.push(command);
      if (command[0] === "whoami")
        return JSON.stringify({
          accounts: [{ id: process.env.CLOUDFLARE_ACCOUNT_ID || "account1" }],
        });
      if (command[0] === "d1" && command[1] === "list")
        return JSON.stringify(
          databaseExists ? [{ name, uuid: "new-database" }] : [],
        );
      if (command[0] === "d1" && command[1] === "create") {
        databaseExists = true;
        return "created";
      }
      if (command[0] === "r2" && command[2] === "list") return "";
      if (command[0] === "r2" && command[2] === "create") return "created";
      if (command[1] === "migrations") return "applied";
      if (command[0] === "deploy")
        return `Deployed https://${name}.test.workers.dev`;
      throw Error("unexpected command " + command);
    };
    const result = await deployCloudflare({
      ...parseDeploymentArgs(args),
      directory,
      run,
      onProgress() {},
    });
    assert.equal(result.endpoint, `https://${name}.test.workers.dev`);
    for (const [prefix, location] of [
      [["d1", "create", name], d1],
      [["r2", "bucket", "create", name], r2],
    ]) {
      const creation = calls.find((command) =>
        prefix.every((value, i) => value === command[i]),
      );
      assert.ok(creation);
      if (location)
        assert.equal(creation[creation.indexOf("--location") + 1], location);
      else assert.ok(!creation.includes("--location"));
    }
    const state = JSON.parse(
      readFileSync(join(directory, "deployment.json"), "utf8"),
    );
    assert.equal(state.d1Location, d1);
    assert.equal(state.r2Location, r2);
  },
);

test.for([false, true])(
  "same-name resources are reused, including a changed database UUID (saved state: %s)",
  async (saved, t) => {
    const directory = temporaryDeployment(t);
    const name = "shared-notes";
    if (saved) {
      privateJson(join(directory, "deployment.json"), {
        target: "production",
        name,
        accountId: process.env.CLOUDFLARE_ACCOUNT_ID || "account1",
        databaseId: "previous-id",
        bucketName: name,
      });
      privateJson(join(directory, "secrets.json"), {
        APP_TOKEN: "saved-token",
      });
    }
    const calls = [];
    const run = async (args) => {
      calls.push(args);
      if (args[0] === "whoami")
        return JSON.stringify({
          accounts: [{ id: process.env.CLOUDFLARE_ACCOUNT_ID || "account1" }],
        });
      if (args[0] === "d1" && args[1] === "list")
        return JSON.stringify([
          { name: "other", uuid: "other-id" },
          { name, uuid: "existing-id" },
        ]);
      if (args[0] === "r2" && args[2] === "list")
        return `name: other\n\nname: ${name}\ncreation_date: 2026-12-07`;
      if (args[1] === "migrations") return "applied";
      if (args[0] === "deploy")
        return `Deployed https://${name}.test.workers.dev`;
      throw Error("unexpected command " + args);
    };
    const messages = [];
    const result = await deployCloudflare({
      name,
      directory,
      d1Location: "apac",
      r2Location: "weur",
      run,
      onProgress: (message) => messages.push(message),
    });
    assert.ok(
      !calls.some(
        (args) => args.includes("create") || args.includes("--location"),
      ),
    );
    const config = JSON.parse(
      readFileSync(join(directory, "wrangler.json"), "utf8"),
    );
    assert.equal(config.name, name);
    assert.equal(config.d1_databases[0].database_id, "existing-id");
    assert.equal(config.r2_buckets[0].bucket_name, name);
    assert.ok(messages.some((message) => message.startsWith("复用 D1")));
    assert.ok(messages.some((message) => message.startsWith("复用 R2")));
    if (saved) assert.equal(result.token, "saved-token");
  },
);

test("named deployments isolate local credentials and retain existing root deployments", (t) => {
  const base = temporaryDeployment(t);
  assert.equal(deploymentDirectory({}, base), base);
  assert.equal(
    deploymentDirectory({ name: "my-notes" }, base),
    join(base, "deployments/my-notes"),
  );
  privateJson(join(base, "deployment.json"), {
    name: "anynote-backup-12345678",
  });
  assert.equal(
    deploymentDirectory({ name: "anynote-backup-12345678" }, base),
    base,
  );
  assert.equal(
    deploymentDirectory({}, base),
    join(base, "deployments/anynote"),
  );
  assert.notEqual(
    deploymentDirectory({ name: "my-notes" }, base),
    deploymentDirectory({ name: "other-notes" }, base),
  );
});

test.for([
  { name: "../outside" },
  { name: "Uppercase" },
  { name: "ab" },
  { name: "-invalid" },
  { name: "invalid-" },
  { name: "a".repeat(64) },
  { d1Location: "mars" },
  { r2Location: "eu" },
])(
  "invalid deployment options fail before Cloudflare calls: %j",
  async (options, t) => {
    let calls = 0;
    const directory = temporaryDeployment(t);
    await assert.rejects(
      deployCloudflare({
        ...options,
        directory,
        run() {
          calls++;
        },
        onProgress() {},
      }),
      /资源名称|区域/,
    );
    assert.equal(calls, 0);
    assert.ok(!existsSync(join(directory, "deployment.json")));
  },
);

test("unknown or incomplete CLI options are rejected", () => {
  assert.throws(() => parseDeploymentArgs(["--region", "apac"]));
  assert.throws(() => parseDeploymentArgs(["--name"]));
  assert.throws(() => parseDeploymentArgs(["extra"]));
});

test("retry keeps the creation regions and reuses a database created before bucket failure", async (t) => {
  const directory = temporaryDeployment(t);
  const calls = [];
  let databaseExists = false;
  let failBucket = true;
  const run = async (args) => {
    calls.push(args);
    if (args[0] === "whoami")
      return JSON.stringify({
        accounts: [{ id: process.env.CLOUDFLARE_ACCOUNT_ID || "account1" }],
      });
    if (args[0] === "d1" && args[1] === "list")
      return JSON.stringify(
        databaseExists ? [{ name: "anynote", uuid: "database1" }] : [],
      );
    if (args[0] === "d1" && args[1] === "create") {
      databaseExists = true;
      return "created";
    }
    if (args[0] === "r2" && args[2] === "list") return "";
    if (args[0] === "r2" && args[2] === "create") {
      if (failBucket) {
        failBucket = false;
        throw Error("bucket unavailable");
      }
      return "created";
    }
    if (args[1] === "migrations") return "applied";
    if (args[0] === "deploy")
      return "Deployed https://anynote.test.workers.dev";
    throw Error("unexpected command " + args);
  };
  await assert.rejects(
    deployCloudflare({
      directory,
      d1Location: "apac",
      r2Location: "weur",
      run,
      onProgress() {},
    }),
    /bucket unavailable/,
  );
  await deployCloudflare({ directory, run, onProgress() {} });
  assert.equal(
    calls.filter((args) => args[0] === "d1" && args[1] === "create").length,
    1,
  );
  const attempts = calls.filter(
    (args) => args[0] === "r2" && args[2] === "create",
  );
  assert.equal(attempts.length, 2);
  assert.ok(
    attempts.every((args) => args[args.indexOf("--location") + 1] === "weur"),
  );
});
test.for(["production", "acceptance"])(
  "%s deployment creates isolated resources, passes secrets by file, and safely resumes",
  async (target, t) => {
    const directory = temporaryDeployment(t);
    let databases = [],
      buckets = [],
      calls = [],
      failDeploy = true;
    const run = async (args, options) => {
      calls.push(args);
      assert.equal(
        options.accountId,
        process.env.CLOUDFLARE_ACCOUNT_ID || "account1",
      );
      const name = JSON.parse(
        readFileSync(join(directory, "deployment.json"), "utf8"),
      ).name;
      if (args[0] === "whoami")
        return JSON.stringify({
          accounts: [{ id: process.env.CLOUDFLARE_ACCOUNT_ID || "account1" }],
        });
      if (args[0] === "d1" && args[1] === "list")
        return JSON.stringify(databases);
      if (args[0] === "d1" && args[1] === "create") {
        databases.push({ name, uuid: "database1" });
        return "created";
      }
      if (args[0] === "r2" && args[2] === "list")
        return buckets.map((name) => "name:  " + name).join("\n");
      if (args[0] === "r2" && args[2] === "create") {
        buckets.push(name);
        return "created";
      }
      if (args[0] === "d1" && args[1] === "migrations") return "applied";
      if (args[0] === "deploy") {
        assert.ok(args.includes("--secrets-file"));
        const secrets = JSON.parse(readFileSync(args.at(-1), "utf8"));
        assert.equal(secrets.APP_TOKEN.length, 64);
        assert.ok(!args.includes(secrets.APP_TOKEN));
        if (failDeploy) {
          failDeploy = false;
          throw Error("lost deploy response " + secrets.APP_TOKEN);
        }
        return "Deployed https://" + name + ".test.workers.dev";
      }
      throw Error("unexpected command " + args);
    };
    // whoami runs before a state exists.
    const adapter = (args, options) =>
      args[0] === "whoami"
        ? JSON.stringify({
            accounts: [{ id: process.env.CLOUDFLARE_ACCOUNT_ID || "account1" }],
          })
        : run(args, options);
    await assert.rejects(
      deployCloudflare({ target, directory, run: adapter, onProgress() {} }),
      /lost deploy response/,
    );
    const originalToken = JSON.parse(
      readFileSync(join(directory, "secrets.json"), "utf8"),
    ).APP_TOKEN;
    assert.equal(managedCloudConfig(directory), null);
    assert.ok(
      !readFileSync(join(directory, "deployment.json"), "utf8").includes(
        originalToken,
      ),
    );
    const result = await deployCloudflare({
      target,
      directory,
      run: adapter,
      onProgress() {},
    });
    assert.equal(result.token, originalToken);
    const state = JSON.parse(
      readFileSync(join(directory, "deployment.json"), "utf8"),
    );
    assert.equal(state.target, target);
    assert.equal(
      state.name,
      target === "production" ? "anynote" : "anynote-acceptance",
    );
    assert.deepEqual(
      await deployCloudflare({
        target,
        directory,
        run: adapter,
        onProgress() {},
      }),
      result,
    );
    assert.deepEqual(managedCloudConfig(directory), result);
    assert.equal(databases.length, 1);
    assert.equal(buckets.length, 1);
    assert.equal(
      calls.filter((args) => args[1] === "create" || args[2] === "create")
        .length,
      2,
    );
    const config = JSON.parse(
      readFileSync(join(directory, "wrangler.json"), "utf8"),
    );
    assert.equal(
      config.main,
      resolve("apps/cloudflare-backup/dist/src/index.js"),
    );
    assert.equal(config.d1_databases[0].database_id, "database1");
    assert.equal(config.r2_buckets[0].bucket_name, config.name);
    assert.equal(config.durable_objects, undefined);
    assert.deepEqual(config.migrations[1].deleted_classes, [
      "MaintenanceCoordinator",
    ]);
    assert.deepEqual(config.migrations[0].new_sqlite_classes, [
      "MaintenanceCoordinator",
    ]);
    for (const [index, args] of calls.entries())
      if (args[0] === "deploy")
        assert.deepEqual(calls[index - 1].slice(0, 3), [
          "d1",
          "migrations",
          "apply",
        ]);
    assert.ok(!JSON.stringify(config).includes(originalToken));
    assert.ok(
      !readFileSync(join(directory, "deployment.json"), "utf8").includes(
        originalToken,
      ),
    );
    if (process.platform !== "win32")
      assert.equal(
        statSync(join(directory, "secrets.json")).mode & 0o777,
        0o600,
      );
  },
);

test.for([
  ["missing secrets", /凭据缺失/],
  ["missing state", /状态缺失/],
  ["wrong target", /目标不匹配/],
  ["wrong account", /另一账号/],
  ["migration failure", /migration failed/],
])(
  "existing deployment refuses unsafe upgrade: %s",
  async ([scenario, error], t) => {
    const directory = temporaryDeployment(t);
    const stateFile = join(directory, "deployment.json");
    const secretsFile = join(directory, "secrets.json");
    const state = {
      format: "anynote.cloudflare-deployment.v1",
      target: scenario === "wrong target" ? "acceptance" : "production",
      accountId:
        scenario === "wrong account"
          ? "other-account"
          : process.env.CLOUDFLARE_ACCOUNT_ID || "account1",
      name: "anynote",
      databaseId: "database1",
      bucketName: "anynote",
      endpoint: "https://anynote.test.workers.dev",
      status: "deployed",
    };
    if (scenario !== "missing state") privateJson(stateFile, state);
    if (scenario !== "missing secrets")
      privateJson(secretsFile, { APP_TOKEN: "original-token" });
    const calls = [];
    const run = async (args) => {
      calls.push(args);
      if (args[0] === "whoami")
        return JSON.stringify({
          accounts: [
            { id: process.env.CLOUDFLARE_ACCOUNT_ID || "account1" },
            { id: "other-account" },
          ],
        });
      if (args[0] === "d1" && args[1] === "list")
        return JSON.stringify([{ name: state.name, uuid: "database1" }]);
      if (args[0] === "r2" && args[2] === "list") return `name: ${state.name}`;
      if (args[0] === "d1" && args[1] === "migrations")
        throw Error("migration failed");
      throw Error("unexpected command " + args);
    };
    // An explicit account selection must not replace a saved deployment's account.
    const priorAccount = process.env.CLOUDFLARE_ACCOUNT_ID;
    if (scenario === "wrong account")
      process.env.CLOUDFLARE_ACCOUNT_ID = "account1";
    try {
      await assert.rejects(
        deployCloudflare({ directory, run, onProgress() {} }),
        error,
      );
    } finally {
      if (priorAccount === undefined) delete process.env.CLOUDFLARE_ACCOUNT_ID;
      else process.env.CLOUDFLARE_ACCOUNT_ID = priorAccount;
    }
    assert.ok(
      !calls.some((args) => args.includes("create") || args[0] === "deploy"),
    );
    if (existsSync(secretsFile))
      assert.equal(
        JSON.parse(readFileSync(secretsFile, "utf8")).APP_TOKEN,
        "original-token",
      );
  },
);

test("deployed service checks authentication, capabilities and sync listing without writes", async () => {
  const calls = [];
  await verifyCloudflare(
    { endpoint: "https://backup.test", token: "secret" },
    async (url, options) => {
      calls.push({ url, options });
      if (!options.headers.Authorization)
        return new Response(null, { status: 401 });
      assert.equal(options.headers.Authorization, "Bearer secret");
      return Response.json(
        url.pathname === "/v1/notebooks"
          ? { notebooks: [] }
          : {
              capabilities: [
                "d1-records-v1",
                "record-sync-v1",
                "transfer-resume-v1",
                "browse-sync-v1",
              ],
            },
      );
    },
  );
  assert.deepEqual(
    calls.map(({ url }) => url.pathname),
    ["/v1/capabilities", "/v1/capabilities", "/v1/notebooks"],
  );
  assert.ok(
    calls.every(
      ({ options }) => !options.method && options.redirect === "error",
    ),
  );
});

test.for([
  ["open service", /鉴权检查失败/],
  ["wrong token", /HTTP 401/],
  ["old worker", /缺少能力/],
  ["database failure", /HTTP 500/],
  ["invalid listing", /响应格式错误/],
])("service verification rejects %s", async ([scenario, error]) => {
  const waits = [];
  await assert.rejects(
    verifyCloudflare(
      { endpoint: "https://backup.test", token: "secret" },
      async (url, options) => {
        if (!options.headers.Authorization)
          return new Response(null, {
            status: scenario === "open service" ? 200 : 401,
          });
        if (scenario === "wrong token")
          return new Response(null, { status: 401 });
        if (url.pathname === "/v1/capabilities")
          return Response.json({
            capabilities:
              scenario === "old worker"
                ? []
                : [
                    "d1-records-v1",
                    "record-sync-v1",
                    "transfer-resume-v1",
                    "browse-sync-v1",
                  ],
          });
        if (scenario === "database failure")
          return new Response(null, { status: 500 });
        return Response.json(
          scenario === "invalid listing" ? {} : { notebooks: [] },
        );
      },
      { wait: async (delay) => waits.push(delay) },
    ),
    error,
  );
  assert.deepEqual(
    waits,
    scenario === "database failure" ? [2000, 4000, 8000, 16000] : [],
  );
});

test("service verification retries temporary failures at each read-only check", async () => {
  const attempts = new Map();
  const retries = [];
  const waits = [];
  await verifyCloudflare(
    { endpoint: "https://backup.test", token: "secret" },
    async (url, options) => {
      const authenticated = !!options.headers.Authorization;
      const key = `${url.pathname}:${authenticated}`;
      const attempt = (attempts.get(key) ?? 0) + 1;
      attempts.set(key, attempt);
      assert.equal(options.method, undefined);
      assert.equal(options.redirect, "error");
      if (!authenticated)
        return new Response("", { status: attempt === 1 ? 404 : 401 });
      assert.equal(options.headers.Authorization, "Bearer secret");
      if (url.pathname === "/v1/capabilities") {
        if (attempt === 1) throw new TypeError("fetch failed");
        return Response.json({
          capabilities: [
            "d1-records-v1",
            "record-sync-v1",
            "transfer-resume-v1",
            "browse-sync-v1",
          ],
        });
      }
      return attempt === 1
        ? new Response("", { status: 503 })
        : Response.json({ notebooks: [] });
    },
    {
      wait: async (delay) => waits.push(delay),
      onRetry: (retry) => retries.push(retry),
    },
  );
  assert.deepEqual([...attempts.values()], [2, 2, 2]);
  assert.deepEqual(waits, [2000, 2000, 2000]);
  assert.deepEqual(retries, [
    { path: "/v1/capabilities", status: 404, delayMs: 2000 },
    { path: "/v1/capabilities", status: undefined, delayMs: 2000 },
    { path: "/v1/notebooks", status: 503, delayMs: 2000 },
  ]);
});

test.for([404, 429, 500, 502, 503, 504, "network"])(
  "service verification bounds retries for persistent %s failures",
  async (status) => {
    let calls = 0;
    const waits = [];
    await assert.rejects(
      verifyCloudflare(
        { endpoint: "https://backup.test", token: "secret" },
        async () => {
          calls++;
          if (status === "network") throw new TypeError("fetch failed");
          return new Response("", { status });
        },
        { wait: async (delay) => waits.push(delay) },
      ),
      status === "network"
        ? /fetch failed/
        : new RegExp(`预期 401，收到 ${status}`),
    );
    assert.equal(calls, 5);
    assert.deepEqual(waits, [2000, 4000, 8000, 16000]);
  },
);
test("Wrangler JSON output handles preamble and ANSI without accepting missing data", () => {
  assert.deepEqual(
    parseJsonOutput('warning\n\u001b[32m[{"uuid":"id"}]\u001b[0m'),
    [{ uuid: "id" }],
  );
  assert.throws(() => parseJsonOutput("no JSON"), /JSON/);
});
