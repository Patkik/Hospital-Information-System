//! Multi-Pod SMART on FHIR v2.2.0 Single-Flight Token Broker
//! (PostgreSQL SELECT ... FOR UPDATE + token_version CAS fencing).

use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use thiserror::Error;
use uuid::Uuid;

#[derive(Error, Debug)]
pub enum TokenBrokerError {
    #[error("connection {0} not found for tenant")]
    ConnectionNotFound(Uuid),

    #[error("refresh token reuse detected for family {family_id}; family revoked")]
    RefreshTokenReuseDetected { family_id: Uuid },

    #[error("SMART token endpoint timed out within lock window")]
    TokenEndpointTimeout,

    #[error("token_version CAS conflict for connection {0}")]
    CasConflict(Uuid),

    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

#[derive(Debug, sqlx::FromRow)]
pub struct OAuthConnectionRow {
    pub connection_id: Uuid,
    pub tenant_id: Uuid,
    pub token_version: i64,
    pub expires_at: DateTime<Utc>,
    pub granted_scopes: String,
    pub ciphertext_tokens: Vec<u8>,
    pub wrapped_dek: Vec<u8>,
}

pub struct RefreshedTokenBundle {
    pub ciphertext_tokens: Vec<u8>,
    pub wrapped_dek: Vec<u8>,
    pub granted_scopes: String,
    pub new_expires_at: DateTime<Utc>,
}

/// Single-flight PostgreSQL token broker preventing multi-pod refresh-token replay races.
pub struct SmartTokenBroker {
    pool: PgPool,
}

impl SmartTokenBroker {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Acquires a row-level lock (`FOR UPDATE`), checks proactive 75-85% TTL window,
    /// and updates tokens atomically with `token_version` CAS fencing.
    pub async fn get_or_refresh_connection<F, Fut>(
        &self,
        tenant_id: Uuid,
        connection_id: Uuid,
        ttl_seconds: i64,
        jitter_seconds: i64,
        refresh_fn: F,
    ) -> Result<OAuthConnectionRow, TokenBrokerError>
    where
        F: FnOnce(OAuthConnectionRow) -> Fut,
        Fut: std::future::Future<Output = Result<RefreshedTokenBundle, TokenBrokerError>>,
    {
        let mut tx: Transaction<'_, Postgres> = self.pool.begin().await?;
        sqlx::query("SELECT set_config('app.current_tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await?;

        let row = sqlx::query_as::<_, OAuthConnectionRow>(
            r#"
            SELECT connection_id, tenant_id, token_version, expires_at,
                   granted_scopes, ciphertext_tokens, wrapped_dek
            FROM oauth_connections
            WHERE connection_id = $1
            FOR UPDATE
            "#,
        )
        .bind(connection_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(TokenBrokerError::ConnectionNotFound(connection_id))?;

        // Proactive refresh at ~80% TTL minus jitter; if another pod already refreshed, adopt fresh row.
        let refresh_threshold =
            Utc::now() + Duration::seconds((ttl_seconds / 5) + jitter_seconds.clamp(30, 90));
        if row.expires_at > refresh_threshold {
            tx.commit().await?;
            return Ok(row);
        }

        let expected_version = row.token_version;
        let updated = refresh_fn(row).await?;

        let res = sqlx::query(
            r#"
            UPDATE oauth_connections
            SET ciphertext_tokens = $1,
                wrapped_dek = $2,
                granted_scopes = $3,
                expires_at = $4,
                token_version = token_version + 1,
                updated_at = NOW()
            WHERE connection_id = $5 AND token_version = $6
            "#,
        )
        .bind(&updated.ciphertext_tokens)
        .bind(&updated.wrapped_dek)
        .bind(&updated.granted_scopes)
        .bind(updated.new_expires_at)
        .bind(connection_id)
        .bind(expected_version)
        .execute(&mut *tx)
        .await?;

        if res.rows_affected() != 1 {
            return Err(TokenBrokerError::CasConflict(connection_id));
        }

        let fresh_row = sqlx::query_as::<_, OAuthConnectionRow>(
            r#"
            SELECT connection_id, tenant_id, token_version, expires_at,
                   granted_scopes, ciphertext_tokens, wrapped_dek
            FROM oauth_connections
            WHERE connection_id = $1
            "#,
        )
        .bind(connection_id)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(fresh_row)
    }

    /// Revokes an entire refresh token family if out-of-grace reuse is detected (RFC 9700).
    pub async fn revoke_refresh_family(
        &self,
        tenant_id: Uuid,
        family_id: Uuid,
    ) -> Result<u64, TokenBrokerError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT set_config('app.current_tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await?;

        let res = sqlx::query(
            r#"
            UPDATE refresh_tokens
            SET status = 'revoked'
            WHERE family_id = $1 AND status <> 'revoked'
            "#,
        )
        .bind(family_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(res.rows_affected())
    }
}
