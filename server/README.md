# flare-admin server

可执行 crate `flare-admin`：只有入口和装配。

```text
src/main.rs · lib.rs · error.rs
src/interface/http/routes.rs     唯一路由表
src/interface/http/guard/        会话 Cookie、CSRF、个人令牌、权限、审计原因、幂等、客户端 IP、语言协商、租户作用域
src/interface/http/<ctx>/        薄处理函数与 DTO：iam、tenancy、audit、settings、jobs、notices、dictionary、files、asset
src/bootstrap/                   config.rs、wire/<ctx>.rs（装配与连接池）、initial/（初始化、数据库角色、平台管理员）
resources/                       数据库角色 SQL、后端语言包
tests/                           路由与权限目录测试；*_pg 测试需要数据库，默认忽略
```

子命令：

```sh
flare-admin [--role=api|worker|all]   # 默认 all
flare-admin initialize                # migrate 登录，空库建模型；完成后重放只做校验
flare-admin bootstrap                 # 创建 platform_admin；重放不改密码
flare-admin db-roles --api <login> --worker <login> --reader <login> --migrator <login>
```

服务只校验初始模型，从不执行 DDL。API 需要 `DATABASE_URL`（api 登录）与 `FLARE_PLATFORM_READER_DATABASE_URL`；worker 需要 `FLARE_PLATFORM_WORKER_DATABASE_URL`；必须配置 `FLARE_IAM_SIGNING_KEY`。完整变量见仓库根目录 `.env.example`。
