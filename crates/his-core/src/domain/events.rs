//! In-process domain events for cross-module coordination and Clarity/Caboodle reporting.
//! Events carry correlation IDs only (never raw PHI, tokens, or credentials).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Non-PHI domain events emitted across bounded contexts inside the modular monolith.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event_type", rename_all = "snake_case")]
pub enum DomainEvent {
    PatientAdmitted {
        tenant_id: Uuid,
        encounter_id: Uuid,
        occurred_at: DateTime<Utc>,
    },
    ShiftSignedIn {
        tenant_id: Uuid,
        shift_id: Uuid,
        duration_seconds: i64,
        occurred_at: DateTime<Utc>,
    },
    ShiftSignedOut {
        tenant_id: Uuid,
        shift_id: Uuid,
        occurred_at: DateTime<Utc>,
    },
    MedicationAdministered {
        tenant_id: Uuid,
        mar_entry_id: Uuid,
        occurred_at: DateTime<Utc>,
    },
    ChargeCaptured {
        tenant_id: Uuid,
        account_id: Uuid,
        amount_cents: i64,
        occurred_at: DateTime<Utc>,
    },
    FeatureFlagChanged {
        tenant_id: Uuid,
        module_key: String,
        to_state: String,
        occurred_at: DateTime<Utc>,
    },
}

/// In-process publisher contract consumed by bounded contexts and Clarity/Caboodle projections.
pub trait DomainEventPublisher: Send + Sync {
    /// Emits a non-PHI domain event for downstream consumers.
    fn publish(&self, event: DomainEvent);
}
