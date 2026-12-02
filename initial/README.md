# 初始数据库模型

`schema.sql` 是全新部署的唯一模型，`seeds.sql` 是系统种子（ID 租约槽位、内置定时任务），不含任何员工或业务数据。

`flare-admin initialize` 用 migrate 登录（库所有者，是各上下文 owner 角色的成员）在**一个事务**里执行模型、种子、代码权限目录与版本记录；拒绝非空库和 api / worker / superuser 身份。已完成的完全一致重放只做校验。

每个上下文一个 schema，由 NOLOGIN 的 `platform_<ctx>_owner` 拥有：kernel、iam、catalog（租户）、audit、notices、dictionary、files、asset。另有 `*_read` 视图 schema 供跨上下文只读。api / worker 读写自己被授权的表，reader 只有 SELECT。

正式发布前只有一个初始模型：模型变化直接改这两个文件，旧库重建，不写升级脚本。
