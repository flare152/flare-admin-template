# 管理面契约

- `fragments/*.json`：评审过的 OpenAPI 片段，按上下文分文件，描述实际的请求与响应序列化。
- `management-v1.openapi.json`：`scripts/management_contract.py --write` 由片段与路由表构建的产物。
- `management-v1.sources.json`：产物摘要与相关 Rust 源码指纹；`--check` 发现源码变化即要求重新评审。

构建时校验：路由表与编译导出的路由快照一致；每条路由都有且只有一个契约操作；路径参数、审计原因头、响应结构齐全；`$ref` 都能解析。路由变化后运行 `make contract`，评审片段与产物的差异再提交。
