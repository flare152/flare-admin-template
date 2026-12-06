# Files 对象存储

模板的 Files 上下文持有租户授权与文件元数据。默认由 PostgreSQL 同事务保存元数据和字节。新库可用 S3 保存字节，REST 路由和 DTO、租户限定、文件名检查及 10 MB 上限沿用 Files 的设置。

## 部署

1. 在 RustFS 或经实际验收的 S3 服务上创建一个**私有、已开启版本控制**的 Files 专用桶。桶名、端点与凭据来自部署方。运行时使用 `GetBucketVersioning` 校验桶，API 需要读写对象权限，worker 需要读取元数据并删除对象与版本。配置凭据时按部署角色限制桶与 `files/` 前缀。
2. 构建 `cargo build --locked -p flare-admin --features files-s3`。
3. 在 initializer、bootstrap、API 与 worker 上都设置 `FLARE_FILES_BACKEND=s3`。运行期还需要 `FLARE_FILES_S3_BUCKET`、`FLARE_FILES_S3_ACCESS_KEY` 与 `FLARE_FILES_S3_SECRET_KEY`。凭据值为 `env:NAME` 或 `file:/absolute/path`，例如 [.env.example](../.env.example)。RustFS 一般使用显式 `FLARE_FILES_S3_ENDPOINT`、`FLARE_FILES_S3_PATH_STYLE=true` 与签名区 `FLARE_FILES_S3_REGION`。端点使用 HTTPS，HTTP 只供回环测试。
4. 在独立 migrator 登录上对空库运行 `flare-admin initialize`。S3 配置登记专用表与清理作业，运行时摘要检查会拒绝不匹配的后端。已有数据库继续使用初始化时选择的后端。切换需要单独的数据迁移与验证。
5. 保持 worker 运行。它领取 `files.s3_cleanup`，每次最多回收 10 个已失效对象。对象服务或删除暂时不可用时，未确认的记录可在领取超时后再次处理。

## 持久化与故障语义

上传先在 PostgreSQL 创建绑定租户的预约，再用随机且不重用的对象键提交有尺寸和 SHA-256 校验的条件写。文件元数据和版本引用在后续事务中一起提交。对象服务调用独立于数据库事务。若文件写入、客户端等待或提交确认中断，尚未发布的预约最终由 worker 回收，已提交的对象继续可读。worker 用领取标记避免已被收尾的预约变为可见文件。

下载先用已认证的租户和文件 ID 查找已发布版本，由服务代理读取与校验内容。删除先提交 PostgreSQL 的不可访问状态，后台异步删除准确的对象版本。恢复备份时同时核对文件元数据、对象版本及摘要。存储 API 的现有语义边界是一次请求内的上传与读取，恢复动作由预约与清理任务执行。

## 独立 Rust 应用使用

`flare-admin-storage-s3::api` 提供固定 bucket 的 SDK 适配，接收宿主配置与 AWS 凭据提供者。支持条件创建、HEAD、有限 Range、按版本删除、限时签名和有界流式读取。对 S3 传输的依赖由 Files 的 `s3` feature 选择。常规宿主构建不启用该依赖。

传输适配器使用服务端生成的对象键。若产品直接返回预签名 PUT，调用者需照带签名的请求头发送，并通过自己的流程验证与发布。文件后台使用已认证请求流经代理，当前提供单对象传输。

## 真栈验证

`make test-rustfs` 启动固定镜像的私有 RustFS 容器与仅监听临时 Unix socket 的 PostgreSQL（16+）。测试覆盖条件 PUT、SHA-256 拒绝、显式范围、预签名 PUT/GET、精确版本删除、后端初始化检查、真实数据库权限、跨租户拒绝、元数据提交失败后的清理与重放。容器及数据库在结束时清理。Podman 用户可设置 `CONTAINER_TOOL=podman`，PostgreSQL bin 可用 `PG_BIN` 指定。
