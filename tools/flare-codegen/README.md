# flare-codegen

独立、按需使用的 Rust 开发工具 crate。只依赖 serde、serde_json 和标准库，不依赖 Flare 的业务服务、Axum、SQLx 或 Python。模板通过 include_str! 随库与 CLI 编译，不需要另行复制脚本目录。

后台应用的 dependencies 不包含本 crate，代码生成器不会编入后台二进制；需要时显式运行或安装。

## 命令行

在 Flare 模板项目根目录：

```sh
cargo run -p flare-codegen -- --spec examples/modules/article.json
cargo run -p flare-codegen -- --spec examples/modules/article.json --write
```

独立安装到本机后，可对兼容的 Flare 项目使用：

```sh
cargo install --path tools/flare-codegen
flare-codegen --root /path/to/admin-project --spec /path/to/module.json
```

不传 --write 只预览。生成器不访问数据库，不下载依赖，不启动应用，也不授予角色权限。目标项目使用 Rustfmt/Prettier 时会复用已安装的格式化工具。写入后依次运行 `cargo check --workspace`、`make contract`、`make check`、`make test`。

## 库 API

可在自己的开发工具/xtask crate 中按需引入本地依赖：

```toml
[dependencies]
flare-codegen = { path = "../flare-admin-template/tools/flare-codegen" }
```

```rust,no_run
use flare_codegen::{
    application::{commands::CommandHandler, queries::QueryHandler},
    domain::ModuleSpec,
    infrastructure::Workspace,
};

fn generate() -> flare_codegen::Result<()> {
    let spec = ModuleSpec::from_json(r#"{
        "name":"article", "resource":"articles", "title":"内容管理", "fields":[]
    }"#)?;
    let workspace = Workspace::new("/path/to/admin-project")?;
    let plan = QueryHandler(workspace.clone()).preview(&spec)?;
    for path in plan.files().keys() {
        println!("{path}");
    }
    // Only explicitly apply after the caller has chosen to generate.
    CommandHandler(workspace).generate(plan)
}
```

代码结构遵循 domain / application / infrastructure：领域定义验证 schema，QueryHandler 只读取项目快照并生成计划（新文件与共享文件里的精确登记，锚点缺失即整次拒绝），CommandHandler 使用写端口应用计划。写入时检查预览快照是否过期，使用文件锁串行生成，拒绝覆盖现有模块和符号链接输出；格式化在暂存目录完成，普通写入错误执行回滚。

当前生成的是租户内单表 CRUD，不是任意现有数据库反向生成器。复杂聚合、关系表及状态机仍应手工建模。生成后正常维护源代码；不能用重新生成覆盖已有业务修改。

完整 schema、权限及版本契约见仓库 docs/code-generation.md。本 crate 尚未发布到 crates.io，以上采用 workspace/path 使用方式。
