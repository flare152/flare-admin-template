//! Pure directory DTO/settings mapping shared by the port consumer and owner.
use super::{TenantAdminMeta, TenantAdminUserDto, TenantDto};
use crate::IamCoreError;
use serde_json::Value;

pub fn tenant_parts_to_settings_blob(
    ta: &TenantAdminMeta,
    extra: &Value,
) -> Result<Value, IamCoreError> {
    let object = extra.as_object().ok_or_else(|| {
        IamCoreError::Validation("error.iam.settings_extra_must_be_a_json_object".into())
    })?;
    let mut map = serde_json::Map::new();
    map.insert(
        "tenant_admin".into(),
        serde_json::json!({ "note": ta.note }),
    );
    for (key, val) in object {
        if key != "tenant_admin" {
            map.insert(key.clone(), val.clone());
        }
    }
    Ok(Value::Object(map))
}

pub fn tenant_blob_to_dto(
    id: String,
    code: String,
    name: String,
    is_active: bool,
    settings: Value,
    tenant_admin_users: Vec<TenantAdminUserDto>,
) -> TenantDto {
    let note = settings
        .get("tenant_admin")
        .and_then(|x| x.get("note"))
        .and_then(|x| {
            x.as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    let mut settings_extra = settings;
    if let Some(object) = settings_extra.as_object_mut() {
        object.remove("tenant_admin");
    }
    TenantDto {
        id,
        code,
        name,
        is_active,
        tenant_admin: TenantAdminMeta { note },
        tenant_admin_users,
        settings_extra,
    }
}
