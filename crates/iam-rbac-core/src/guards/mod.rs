//! 应用服务之上的薄门面：把 HTTP / 消息层传来的 `(tenant_id, user_sub, …)` 交给 [`IamService`]。
//!
//! `super_admin` 短路逻辑实现在 [`IamService::ensure_permission`] 内部；此处不再重复判断。

use crate::application::IamService;
use crate::domain::repository::IamRepository;
use iam_core::IamCoreError;

pub async fn ensure_permission<R: IamRepository>(
    service: &IamService<R>,
    tenant_id: &str,
    user_sub: &str,
    obj: &str,
    act: &str,
) -> Result<(), IamCoreError> {
    service
        .queries()
        .ensure_permission(tenant_id, user_sub, obj, act)
        .await
}

pub async fn ensure_permission_by_code<R: IamRepository>(
    service: &IamService<R>,
    tenant_id: &str,
    user_sub: &str,
    permission_code: &str,
) -> Result<(), IamCoreError> {
    service
        .queries()
        .ensure_permission_by_code(tenant_id, user_sub, permission_code)
        .await
}
