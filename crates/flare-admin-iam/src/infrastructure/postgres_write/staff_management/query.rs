//! Staff queries run on the reader role, with authorization and result in the same snapshot.
use super::{
    Actor, BindingScope, EMPLOYEE_JSON, ROLE_JSON, check_authority, employee, map_error,
    role_bindings, set_transaction_limits, staff_scope,
};
use crate::domain::ports::IamHost;
use flare_admin_kernel::{Error, Result};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use std::collections::BTreeSet;

#[derive(Clone)]
pub struct StaffManagementQueryHandler {
    pool: PgPool,
    host: IamHost,
}

impl StaffManagementQueryHandler {
    pub fn new(pool: PgPool, host: IamHost) -> Self {
        Self { pool, host }
    }

    async fn authorized_transaction(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        code: &str,
    ) -> Result<Transaction<'static, Postgres>> {
        let own = staff_scope(actor, scope)?;
        let mut tx = self
            .pool
            .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .await
            .map_err(map_error)?;
        set_transaction_limits(&mut tx).await?;
        check_authority(&mut tx, actor, &own, scope, code).await?;
        Ok(tx)
    }

    pub async fn employees(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        keyword: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Value> {
        if keyword.len() > 256 {
            return Err(Error::bad("employee search exceeds limit"));
        }
        let mut tx = self
            .authorized_transaction(actor, scope, "admin:rbac:employees")
            .await?;
        let rows: Vec<Value> = sqlx::query_scalar(&format!("SELECT {EMPLOYEE_JSON} FROM platform_iam.flare_iam_employees e
            WHERE e.tenant_id IS NOT DISTINCT FROM NULLIF($1,'') AND ($2='' OR e.username ILIKE '%'||$2||'%' OR e.display_name ILIKE '%'||$2||'%')
            ORDER BY e.created_at DESC,e.id LIMIT $3 OFFSET $4"))
            .bind(scope.id()).bind(keyword).bind(limit.clamp(1,200)).bind(offset.max(0)).fetch_all(&mut *tx).await.map_err(map_error)?;
        tx.commit().await.map_err(map_error)?;
        Ok(Value::Array(rows))
    }

    pub async fn permission_catalog(&self, actor: &Actor, scope: &BindingScope) -> Result<Value> {
        let mut tx = self
            .authorized_transaction(actor, scope, "admin:rbac:roles")
            .await?;
        let pool: BTreeSet<String> = if let BindingScope::Tenant(tenant) = scope {
            sqlx::query_scalar("SELECT p.code FROM platform_iam.tenant_permissions tp JOIN platform_iam.flare_iam_permissions p ON p.id=tp.permission_id WHERE tp.tenant_id=$1")
                .bind(tenant).fetch_all(&mut *tx).await.map_err(map_error)?.into_iter().collect()
        } else {
            BTreeSet::new()
        };
        let entries = self
            .host
            .catalog
            .entries()
            .iter()
            .filter(|entry| {
                scope == &BindingScope::Platform
                    || (!entry.platform_only && pool.contains(&entry.code))
            })
            .collect::<Vec<_>>();
        tx.commit().await.map_err(map_error)?;
        serde_json::to_value(entries).map_err(|_| Error::Unavailable)
    }

    pub async fn employee(&self, actor: &Actor, scope: &BindingScope, id: &str) -> Result<Value> {
        let mut tx = self
            .authorized_transaction(actor, scope, "admin:rbac:employees")
            .await?;
        let value = employee(&mut tx, scope, id).await?;
        tx.commit().await.map_err(map_error)?;
        Ok(value)
    }

    pub async fn roles(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        id: Option<&str>,
    ) -> Result<Value> {
        let mut tx = self
            .authorized_transaction(actor, scope, "admin:rbac:roles")
            .await?;
        let rows: Vec<Value> = sqlx::query_scalar(&format!("SELECT {ROLE_JSON} FROM platform_iam.flare_iam_roles r
            WHERE r.scope_type=$1 AND r.tenant_id IS NOT DISTINCT FROM NULLIF($2,'') AND ($3::text IS NULL OR r.id=$3) ORDER BY r.code,r.id LIMIT 4096"))
            .bind(scope.kind()).bind(scope.id()).bind(id).fetch_all(&mut *tx).await.map_err(map_error)?;
        tx.commit().await.map_err(map_error)?;
        if id.is_some() {
            rows.into_iter().next().ok_or(Error::NotFound)
        } else {
            Ok(Value::Array(rows))
        }
    }

    pub async fn bindings(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        subject: &str,
    ) -> Result<Value> {
        let mut tx = self
            .authorized_transaction(actor, scope, "admin:rbac:employees:assign_roles")
            .await?;
        employee(&mut tx, scope, subject).await?;
        let rows: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('role_id',r.id,'code',r.code,'name',r.name,'builtin_key',r.builtin_key,
            'scope_type',b.scope_type,'scope_id',b.scope_id,'expires_at',b.expires_at,'is_effective',e.is_active AND (b.expires_at IS NULL OR b.expires_at>public.ms_now()))
            FROM platform_iam.role_bindings b JOIN platform_iam.flare_iam_roles r ON r.id=b.role_id JOIN platform_iam.flare_iam_employees e ON e.id=b.subject_id
            WHERE b.subject_id=$1 AND b.scope_type=$2 AND b.scope_id=$3 ORDER BY r.code,r.id")
            .bind(subject).bind(scope.kind()).bind(scope.id()).fetch_all(&mut *tx).await.map_err(map_error)?;
        tx.commit().await.map_err(map_error)?;
        Ok(Value::Array(rows))
    }

    pub async fn subject_permissions(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        subject: &str,
    ) -> Result<Value> {
        let mut tx = self
            .authorized_transaction(actor, scope, "admin:rbac:employees:assign_roles")
            .await?;
        employee(&mut tx, scope, subject).await?;
        let auth = role_bindings::staff_authority(&mut tx, subject, scope).await?;
        tx.commit().await.map_err(map_error)?;
        Ok(serde_json::json!(if auth.must_change_password {
            BTreeSet::new()
        } else {
            auth.permissions
        }))
    }
}
