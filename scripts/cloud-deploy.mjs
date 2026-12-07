import {
  deployCloudflare,
  deploymentDirectory,
  parseDeploymentArgs,
  verifyCloudflare,
} from "./cloud/deploy.mjs";
import { resolve } from "node:path";

const options = parseDeploymentArgs(process.argv.slice(2));
if (options.help) {
  console.log(`用法：pnpm run cloud:deploy [--name anynote] [--location apac]
  --name           Worker、D1 和 R2 共用的名称（默认 anynote）
  --location       D1 和 R2 新建区域偏好
  --d1-location    单独指定 D1 区域，覆盖 --location
  --r2-location    单独指定 R2 区域，覆盖 --location
  可选区域：wnam、enam、weur、eeur、apac、oc
  --acceptance     验收环境（默认名称 anynote-acceptance）
同名资源直接复用，区域参数不会迁移已有资源。`);
} else {
  const directory = deploymentDirectory(options);
  const deployment = await deployCloudflare({ ...options, directory });
  console.log(
    "访问令牌：在本机打开 " +
      resolve(directory, "secrets.json") +
      "，读取 APP_TOKEN。",
  );
  console.log("请安全备份部署目录：" + directory);
  try {
    await verifyCloudflare(deployment, undefined, {
      onRetry: ({ path, status, delayMs }) =>
        console.log(
          `服务检查 ${path} 暂未通过（${status ? `HTTP ${status}` : "网络请求失败"}），${delayMs / 1000} 秒后重试。`,
        ),
    });
    console.log("服务检查通过：访问鉴权、协议能力和备份列表。");
  } catch (error) {
    console.error(
      "Worker 已部署，但服务检查未通过；请检查网络和 Worker 日志后重试。",
    );
    console.error(error.message.split(deployment.token).join("[REDACTED]"));
    process.exitCode = 1;
  }
  console.log(
    options.target === "acceptance"
      ? "验收 Worker 已部署；真实云验收需单独运行。"
      : "请在 Anynote「备份与恢复 → 云端备份」填写服务地址和访问令牌，并验证一次备份与恢复。",
  );
}
