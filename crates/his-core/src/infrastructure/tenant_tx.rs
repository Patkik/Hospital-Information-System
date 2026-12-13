//! Fail-closed PostgreSQL Row-Level Security transaction wrapper (`TenantTx`).

use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use thiserror::Error;
use uuid::Uuid;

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

        Ok(Self { tx })
    }
}

impl<'c> TenantTx<'c> {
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
}
