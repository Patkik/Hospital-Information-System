//! Fail-closed PostgreSQL Row-Level Security transaction wrapper (`TenantTx`).

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgPool, Postgres, Transaction};
use thiserror::Error;
use uuid::Uuid;

/// Authenticated tenant and actor context bound to fail-closed RLS transactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TenantContext {
    pub tenant_id: Uuid,
    pub actor_user_id: Uuid,
}

/// Tenant-scoped feature flag state resolved from `public.tenant_feature_flags`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct TenantFeatureFlag {
    pub tenant_id: Uuid,
    pub module_key: String,
    pub is_enabled: bool,
    pub rollout_state: String,
}

/// Errors raised when opening or committing a fail-closed `TenantTx`.
#[derive(Error, Debug)]
pub enum TenantTxError {
    #[error("nil tenant id rejected before opening transaction")]
    NilTenant,
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

/// PostgreSQL transaction pre-bound to `app.current_tenant_id` via `set_config(..., true)`.
pub struct TenantTx<'c> {
    tx: Transaction<'c, Postgres>,
    tenant_id: Uuid,
}

impl TenantTx<'static> {
    /// Rejects `Uuid::nil()` fail-closed before acquiring a pool connection, then
    /// opens a transaction and binds `app.current_tenant_id` locally for that transaction.
    pub async fn begin(pool: &PgPool, tenant_id: Uuid) -> Result<TenantTx<'static>, TenantTxError> {
        if tenant_id.is_nil() {
            return Err(TenantTxError::NilTenant);
        }

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.current_tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await?;

        Ok(Self { tx, tenant_id })
    }

    /// Rejects nil `ctx.tenant_id` fail-closed and opens a transaction bound to `ctx`.
    pub async fn begin_with_context(
        pool: &PgPool,
        ctx: TenantContext,
    ) -> Result<TenantTx<'static>, TenantTxError> {
        Self::begin(pool, ctx.tenant_id).await
    }
}

impl<'c> TenantTx<'c> {
    /// Returns the verified tenant UUID bound to this transaction.
    #[must_use]
    pub fn tenant_id(&self) -> Uuid {
        self.tenant_id
    }

    /// Commits the tenant-scoped transaction.
    pub async fn commit(self) -> Result<(), TenantTxError> {
        self.tx.commit().await?;
        Ok(())
    }
}

impl<'c> AsMut<PgConnection> for TenantTx<'c> {
    /// Returns a mutable PostgreSQL connection handle scoped to this tenant transaction.
    fn as_mut(&mut self) -> &mut PgConnection {
        &mut self.tx
    }
}

/// Resolves the tenant-scoped feature flag row for `module_key` inside an active `TenantTx`.
pub async fn resolve_module_state(
    tx: &mut TenantTx<'_>,
    module_key: &str,
) -> Result<Option<TenantFeatureFlag>, TenantTxError> {
    let tenant_id = tx.tenant_id();
    let row = sqlx::query_as::<_, TenantFeatureFlag>(
        "SELECT tenant_id, module_key, is_enabled, rollout_state FROM public.tenant_feature_flags WHERE tenant_id = $1 AND module_key = $2",
    )
    .bind(tenant_id)
    .bind(module_key)
    .fetch_optional(tx.as_mut())
    .await?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    #[tokio::test]
    async fn tenant_tx_rejects_nil_tenant_without_connecting() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://u:p@127.0.0.1:1/db")
            .expect("lazy pool");

        let res = TenantTx::begin(&pool, Uuid::nil()).await;
        assert!(matches!(res, Err(TenantTxError::NilTenant)));
    }

    #[tokio::test]
    async fn tenant_tx_begin_with_context_rejects_nil_tenant_without_connecting() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://u:p@127.0.0.1:1/db")
            .expect("lazy pool");

        let ctx = TenantContext {
            tenant_id: Uuid::nil(),
            actor_user_id: Uuid::new_v4(),
        };
        let res = TenantTx::begin_with_context(&pool, ctx).await;
        assert!(matches!(res, Err(TenantTxError::NilTenant)));
    }
}
