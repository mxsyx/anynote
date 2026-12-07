import { spawn } from "node:child_process";
import { root } from "./build-retained.mjs";

async function run(command, args) {
  await new Promise((resolve, reject) => {
    const child = spawn(command, args, { cwd: root, stdio: "inherit" });
    child.once("error", reject);
    child.once("exit", (code, signal) =>
      code === 0
        ? resolve()
        : reject(Error(`${command} failed: ${code ?? signal}`)),
    );
  });
}

await run(process.execPath, ["scripts/build-browser-extension.mjs"]);
await run(process.execPath, ["scripts/build-worker.mjs"]);
await run("cargo", [
  "build",
  "--locked",
  "-p",
  "anynote-services",
  "--example",
  "cloud_probe",
]);
await run(process.execPath, ["scripts/test-record-sync.mjs"]);
await run(process.execPath, [
  "node_modules/vitest/vitest.mjs",
  "run",
  "tests/cloud-sync.test.mjs",
  "tests/cloud-surface.test.mjs",
  "tests/cloud-library.test.mjs",
  "tests/cloud-multipart.test.mjs",
]);
