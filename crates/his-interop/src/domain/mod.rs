//! Framework-agnostic FHIR R4, SMART v2.2.0, HL7 v2, and CDS Hooks domain models.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Canonical FHIR R4 CPT URL coding system.
pub const CPT_SYSTEM_URL: &str = "http://www.ama-assn.org/go/cpt";

/// Canonical HL7/FHIR CPT OID coding system (must be supported alongside URL).
pub const CPT_SYSTEM_OID: &str = "urn:oid:2.16.840.1.113883.6.12";

/// Minimum required cryptographic entropy for OAuth `state` parameter (SMART v2.2.0).
pub const MIN_STATE_ENTROPY_BITS: u16 = 122;

/// Strongly-typed tenant boundary identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, InteropDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| InteropDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(InteropDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }
}

/// Supported HL7 v2 clinical messaging families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hl7V2MessageFamily {
    Adt,
    Orm,
    Oru,
    Mdm,
}

/// SMART App Launch v2.2.0 context prefix (`patient`, `user`, or `system`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmartScopeContext {
    Patient,
    User,
    System,
}

/// Validated SMART v2.2.0 granular scope:
/// `[patient|user|system]/[Resource|*].[cruds]?[param=value]` with strict `cruds` order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartScope {
    pub context: SmartScopeContext,
    pub resource: String,
    pub interactions: String,
    pub filter_query: Option<String>,
}

impl SmartScope {
    /// Parses and validates strict SMART v2.2.0 scope grammar and `cruds` ordering.
    pub fn parse(raw: &str) -> Result<Self, InteropDomainError> {
        let (ctx_str, rest) = raw
            .split_once('/')
            .ok_or(InteropDomainError::InvalidSmartScope)?;
        let context = match ctx_str {
            "patient" => SmartScopeContext::Patient,
            "user" => SmartScopeContext::User,
            "system" => SmartScopeContext::System,
            _ => return Err(InteropDomainError::InvalidSmartScope),
        };

        let (resource, perms_and_query) = rest
            .split_once('.')
            .ok_or(InteropDomainError::InvalidSmartScope)?;
        if resource.is_empty()
            || (resource != "*" && !resource.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(InteropDomainError::InvalidSmartScope);
        }

        let (interactions, filter_query) = match perms_and_query.split_once('?') {
            Some((perms, query)) if !query.is_empty() && query.contains('=') => {
                (perms, Some(query.to_owned()))
            }
            Some(_) => return Err(InteropDomainError::InvalidSmartScope),
            None => (perms_and_query, None),
        };

        if !is_strict_cruds_order(interactions) {
            return Err(InteropDomainError::InvalidSmartScopeOrdering);
        }

        Ok(Self {
            context,
            resource: resource.to_owned(),
            interactions: interactions.to_owned(),
            filter_query,
        })
    }
}

fn is_strict_cruds_order(perms: &str) -> bool {
    const CANONICAL: &[u8] = b"cruds";
    if perms.is_empty() || perms.len() > CANONICAL.len() {
        return false;
    }
    let mut cursor = 0usize;
    for byte in perms.bytes() {
        let Some(pos) = CANONICAL.iter().position(|&c| c == byte) else {
            return false;
        };
        if pos < cursor {
            return false;
        }
        cursor = pos + 1;
    }
    true
}

/// Framework-agnostic repository contract for FHIR/HL7 interop audit logs and endpoints.
pub trait InteropEndpointRepository: Send + Sync {
    /// Looks up whether a tenant has registered a SMART client identifier.
    fn client_registered(
        &self,
        tenant_id: TenantId,
        client_id: &str,
    ) -> Result<bool, InteropDomainError>;
}

/// Matchable domain errors for `his-interop`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum InteropDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("invalid SMART v2.2.0 scope syntax")]
    InvalidSmartScope,
    #[error("SMART v2.2.0 interactions must follow strict non-repeating 'cruds' order")]
    InvalidSmartScopeOrdering,
    #[error("invalid FHIR resource identifier")]
    InvalidFhirResourceId,
    #[error("interop persistence unavailable")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_scope_enforces_strict_cruds_order_and_filter_syntax() {
        let ok = SmartScope::parse("patient/Observation.rs?category=vital-signs")
            .expect("valid SMART v2.2.0 scope");
        assert_eq!(ok.context, SmartScopeContext::Patient);
        assert_eq!(ok.resource, "Observation");
        assert_eq!(ok.interactions, "rs");
        assert_eq!(ok.filter_query.as_deref(), Some("category=vital-signs"));

        assert_eq!(
            SmartScope::parse("patient/Observation.sr"),
            Err(InteropDomainError::InvalidSmartScopeOrdering)
        );
        assert_eq!(
            SmartScope::parse("patient/Observation.rr"),
            Err(InteropDomainError::InvalidSmartScopeOrdering)
        );
        assert_eq!(
            SmartScope::parse("admin/Patient.r"),
            Err(InteropDomainError::InvalidSmartScope)
        );
    }
}
