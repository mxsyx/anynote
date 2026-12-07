# Anynote 自托管云端服务

将服务部署到自己的 Cloudflare 账号，为 Anynote 提供云端备份、恢复和浏览器采集。每份部署供个人使用，数据保存在自己的 D1 数据库和私有 R2 bucket 中。D1 保存备份元数据，R2 保存 SQLite 快照分块、附件及清单；每个备份版本可独立恢复，未变化的分块不重复上传。此服务不提供双向实时同步。

## 首次部署

准备：

- Cloudflare 账号，并[开通 R2](https://developers.cloudflare.com/r2/get-started/)；按控制台要求完成订阅和付款设置。
- Node.js 24 或更高版本，及根目录 `package.json` 的 `packageManager` 指定版本的 pnpm。
- 下载或克隆本仓库，进入仓库根目录。仅部署 Worker 不需要安装 Rust 或构建桌面端。

运行：

```sh
pnpm install --frozen-lockfile
pnpm exec wrangler login
pnpm run cloud:deploy
```

登录多个 Cloudflare 账号时，先指定目标账号，再部署：

```sh
export CLOUDFLARE_ACCOUNT_ID=你的账号ID
pnpm run cloud:deploy
```

自动化环境可以通过 `CLOUDFLARE_API_TOKEN` 和 `CLOUDFLARE_ACCOUNT_ID` 授权，替代浏览器登录。管理凭据应允许目标账号内的 Worker 部署、Secret 写入、D1 和 R2 资源管理；参见 [Cloudflare 权限说明](https://developers.cloudflare.com/workers/authorization/)。不要把管理凭据填入 Anynote。

脚本会构建 Worker，默认使用 `anynote` 作为 Worker、D1 和 R2 的共用名称。同账号内存在同名 D1 或 R2 时直接复用，不存在时创建；同名 Worker 会更新部署。随后应用全部 D1 迁移，配置维护用的 SQLite Durable Object，并上传 `APP_TOKEN`。无需手动编辑源码中的 `wrangler.jsonc`，也不需要预先填写 `ANYNOTE_CF_ENDPOINT` / `ANYNOTE_CF_TOKEN`。

可以指定名称和新建资源的区域：

```sh
# 默认名称 anynote，D1 和 R2 均优先创建在亚太
pnpm run cloud:deploy --location apac

# 自定义 Worker、D1、R2 的共用名称
pnpm run cloud:deploy --name my-anynote --location apac

# 分别指定区域；单独参数优先于 --location
pnpm run cloud:deploy --name my-anynote --d1-location apac --r2-location weur

pnpm run cloud:deploy --help
```

名称须为 3–63 位小写字母、数字或连字符，不能以连字符开头或结尾。不同 Cloudflare 账号可使用相同名称。

| 区域参数        | 位置偏好        |
| --------------- | --------------- |
| `apac`          | 亚太            |
| `wnam` / `enam` | 北美西部 / 东部 |
| `weur` / `eeur` | 西欧 / 东欧     |
| `oc`            | 大洋洲          |

区域参数是创建时的位置偏好，不保证实际落点。已有同名资源直接复用并保留原区域，不会因为参数变化而迁移或重建。未指定时使用此前保存的创建偏好；首次未指定时由 Cloudflare 自动选址。参见 [D1 位置](https://developers.cloudflare.com/d1/configuration/data-location/) 与 [R2 位置](https://developers.cloudflare.com/r2/reference/data-location/)。

完成后，终端显示 HTTPS 服务地址及凭据文件位置，默认使用 `workers.dev`。如果账号尚未启用 workers.dev，请先在 Cloudflare Workers 控制台完成子域名设置，再重试。

1. 在本机打开终端显示的 `secrets.json`，复制 `APP_TOKEN` 的值；默认部署位于 `.cloudflare-production/secrets.json`。
2. 在 Anynote「备份与恢复 → 云端备份」填写服务地址和访问令牌。
3. 执行一次包含附件的备份，再恢复并检查正文与附件；恢复会创建新笔记本，保留现有数据。

部署命令会检查无令牌请求是否被拒绝、协议能力是否匹配以及备份列表是否可读取。这些检查不写入笔记数据，也不能替代实际备份与恢复验证。若显示“Worker 已部署，但服务检查未通过”，检查网络及 Worker 日志后重新运行部署命令。

## 保存部署状态

正式部署状态保存在被 Git 忽略的 `.cloudflare-production/`。默认名称使用根目录，自定义名称使用 `deployments/<名称>/` 子目录，各自保存以下文件：

| 文件              | 用途                                                       |
| ----------------- | ---------------------------------------------------------- |
| `deployment.json` | Cloudflare 账号、资源名称、D1 UUID、创建区域偏好和服务地址 |
| `secrets.json`    | 客户端使用的 `APP_TOKEN`；脚本不会在终端打印其值           |
| `wrangler.json`   | 脚本生成的部署配置，每次部署重新生成                       |

安全备份整个目录。更换电脑或重新克隆仓库后，先将目录恢复到仓库根目录再部署。没有本地状态时仍会复用同账号内的同名云资源，但会生成新 Token 并覆盖该 Worker 的 `APP_TOKEN`，已有客户端需要更新令牌。这个目录只保存部署信息，不是云端笔记数据的副本。

旧版本在根目录保存的随机名称部署，可通过 `--name <原名称>` 继续使用原目录和 Token；直接执行不带名称的命令会部署 `anynote`，并将状态保存在 `deployments/anynote/`，不会覆盖旧目录。以命令打印的实际路径为准。

`APP_TOKEN` 是独立应用令牌，不是 Cloudflare 管理凭据。不要将凭据文件提交到 Git、写入 Notebook 或附在问题反馈中。已有部署缺少状态或凭据文件时，脚本会停止；请从备份恢复，不要删除剩余文件来绕过检查。

## 升级

先保留 `.cloudflare-production/`，阅读目标版本的发布说明并备份重要笔记，然后更新到目标发布版本，在仓库根目录运行：

```sh
pnpm install --frozen-lockfile
pnpm run cloud:deploy
```

自定义名称的部署，升级时仍须传入相同的 `--name`。脚本使用本地保存的账号和 Token，查询并复用当前同名资源，先应用新增数据库迁移，再部署 Worker。失败后可用同一命令重试；不存在的资源会重新创建，但不会恢复被删除的数据。当前迁移面向 SQLite 快照协议，不自动转换旧逻辑备份格式；旧格式部署需要独立新环境。

Worker 与客户端应使用匹配版本。发布后再次检查实际备份和恢复。数据库迁移不会随 Worker 代码回滚而撤销；只有确认新 schema 兼容旧代码时才回滚代码。

## 令牌与日常维护

**重置访问令牌：** 在本机密码管理器中生成至少 32 字节的随机令牌，编辑对应部署目录的 `secrets.json` 中的 `APP_TOKEN`，再执行部署命令；自定义部署仍传入相同的 `--name`。部署成功后更新桌面端和浏览器扩展中的令牌，并更新安全备份。仅在 Cloudflare 控制台修改 Secret 会在下次部署时被本地文件覆盖。

**保留与清理：** 在客户端设置备份保留策略并执行清理。当前没有自动定时删除。R2 bucket 保持私有，并保留未完成 multipart 上传的生命周期规则；Cloudflare 默认在 7 天后清理未完成上传。不要用 bucket 对象过期规则直接删除正式备份分块，多个备份可能共享分块。参见 [R2 生命周期](https://developers.cloudflare.com/r2/buckets/object-lifecycles/)。

**费用与运行状态：** 在 Cloudflare 控制台检查 Worker 错误和资源用量。费用取决于请求、计算、数据库操作及对象存储用量；开源软件免费不代表云资源始终免费。以官方 [Workers](https://developers.cloudflare.com/workers/platform/pricing/)、[D1](https://developers.cloudflare.com/d1/platform/pricing/) 和 [R2](https://developers.cloudflare.com/r2/pricing/) 价格为准。

**停用与删除：** 先恢复或导出需要保留的数据，停止客户端使用此云端地址。在 Cloudflare 控制台按 `deployment.json` 中的名称删除 Worker 及关联维护 Durable Object 资源、D1 数据库，清空并删除 R2 bucket。确认云资源已删除后再移除本地部署目录。仅删除 Worker 或本地目录不会删除 D1/R2 数据，也不会停止其存储计费。

## 开发验收环境

开发和故障验收使用独立命令：

```sh
pnpm run cloud:deploy:acceptance
```

该命令默认使用 `anynote-acceptance`，在 `.cloudflare-acceptance/` 保存状态，也支持名称和区域参数。Rust 真实云验收默认读取 `anynote-acceptance` 的本地配置，需单独执行；自定义验收部署需通过 `ANYNOTE_CF_ENDPOINT` / `ANYNOTE_CF_TOKEN` 显式配置验收驱动。不要将故障注入或清理验收指向正式数据，也不要在同账号中为正式环境和验收环境指定相同名称：同名云资源会被复用，本地目录隔离不能隔离同名云资源。旧验收资源可用 `cloud:deploy:acceptance --name <原名称>` 更新。

## 手动部署

需要自行管理配置时，先在 Cloudflare 创建独立 D1 数据库与私有 R2 bucket，填入 `apps/cloudflare-backup/wrangler.jsonc` 的账号、Worker 名称、数据库 UUID 和 bucket 名称，保留 `DB`、`BUCKET`、`MAINTENANCE` 绑定与 Durable Object 迁移。从仓库根目录运行：

```sh
pnpm run build:worker
pnpm exec wrangler d1 migrations apply DB --remote --config apps/cloudflare-backup/wrangler.jsonc
pnpm exec wrangler secret put APP_TOKEN --config apps/cloudflare-backup/wrangler.jsonc
pnpm exec wrangler deploy --config apps/cloudflare-backup/wrangler.jsonc
```

后续可以继续使用同一份手动配置升级。若要改用自动部署，确保 Worker、D1、R2 共用同一个名称，然后运行 `pnpm run cloud:deploy --name <名称>`；脚本会复用同名资源，使用本地生成的配置和 Token 更新 Worker。自定义域名、jurisdiction 等手动配置不由此脚本管理。

## 协议与限制

单次缓冲上传上限 20MiB、控制请求上限 5MiB。当前协议是 `anynote.sqlite` v1（schema v5），正式任务要求能力 `sqlite-assets-v1` / `transfer-resume-v1`，并应用全部迁移至 `0007.sql`；数据库按 1MiB 分块，包含有序块列表和整库 SHA-256，附件作为独立的完整内容哈希文件与数据库共用一份清单。大附件使用 32MiB R2 multipart 传输，私有对象整文件校验通过后才发布。客户端持久保存切点、multipart 回执及 16MiB 下载范围，重启可复用已校验进度；遗留上传和复制会话经手动维护 abort。R2 桶必须保留未完成 multipart 生命周期规则，以兜底创建后登记前的空会话窗口。旧逻辑协议、实体 delta 与旧备份兼容已移除。上传验证真实哈希/长度，staging 对恢复列表不可见；使用事务 guard、分支 CAS 和 D1 batch 原子发布。失败可重试同一 generation，GC 保护保留版本、有效 staging 与恢复 pin。此次 D1 结构面向新环境，已有旧格式部署不自动迁移。

G09 的 `maintenance-lifecycle-v1` 需要 D1 迁移至 `0005.sql`，支持过期上传/孤立 manifest/临时对象的手动回收和维护证据归档，目标保留配置可持久化并预估空间。不会自动定时删除，剩余验证见 [真实老化](../../TODO.md#f012) 与 [容量实测](../../TODO.md#f020)。

目前提供完整 SQLite 快照清单、显式确认的数量/日周月保留与分批 GC、设备接管、恢复 pin，以及旧维护锁的只读诊断与受限释放（`maintenance-admin-v1`）。分块引用参与 GC 保护。尚未提供自动设备接管、动态租户管理或 E2EE。本地合约测试使用 SQLite/R2 内存适配器；每次发布仍需在独立验收环境验证真实 Cloudflare 上传与恢复、去重、客户端中断、幂等和并发 CAS。厂商级断网或区域故障演练尚未覆盖。

## 全新设备版本发现

Worker 公布 `backup-discovery-v1` 能力。认证的 `GET /v1/backups` 跨 Notebook/lineage 列举已提交且未退役的版本，返回 `backups`、`warnings` 和下一页 `cursor`，每页最多 10 个版本；用 `?cursor=…` 继续。接口读取并验证 R2 清单，不修改远端写入身份或版本。

整次手动备份要求 `backup-sets-v1`：同一批次的每份清单携带相同的 `backupSet`（`id`、`createdAt`、`notebooks`），发现接口原样返回该信息。客户端跨分页核对全部成员后，按批次展示一条历史并恢复其中所有笔记本。取消、失败或成员退役导致的缺失会标记为不完整，禁止整次恢复；不按时间接近程度猜测分组。此扩展无需新增 D1 迁移，需要同步更新 Worker 和客户端。

使用匹配的新 Worker 数据库和客户端部署。客户端入口为「备份与恢复 → 云端备份」。
