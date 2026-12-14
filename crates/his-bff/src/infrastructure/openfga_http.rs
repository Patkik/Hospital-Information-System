//! Live HTTP OpenFGA ReBAC adapter with fail-closed semantics and `HIGHER_CONSISTENCY`.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

use crate::{
    domain::{
        AuthzCheckOptions, AuthzClient, AuthzObject, BffDomainError, CapabilityVector,
        ContextualTuple, TenantId,
    },
    infrastructure::{OpenFgaCheckRequest, OpenFgaConfig},
};

#[derive(Debug, Serialize)]
struct OpenFgaWireCheckPayload {
    tuple_key: OpenFgaTupleKey,
    consistency: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    authorization_model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    contextual_tuples: Option<OpenFgaContextualTuples>,
    #[serde(skip_serializing_if = "Option::is_none")]
    context: Option<OpenFgaTimeContext>,
}

#[derive(Debug, Serialize)]
struct OpenFgaContextualTuples {
    tuple_keys: Vec<ContextualTuple>,
}

#[derive(Debug, Serialize)]
struct OpenFgaTimeContext {
    current_time: String,
}

#[derive(Debug, Clone, Serialize)]
struct OpenFgaTupleKey {
    user: String,
    relation: String,
    object: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    condition: Option<OpenFgaRelationshipCondition>,
}

#[derive(Debug, Clone, Serialize)]
struct OpenFgaRelationshipCondition {
    name: &'static str,
    context: OpenFgaShiftConditionContext,
}

#[derive(Debug, Clone, Serialize)]
struct OpenFgaShiftConditionContext {
    shift_start: String,
    shift_duration: String,
}

#[derive(Debug, Serialize)]
struct OpenFgaTupleWriteBucket {
    tuple_keys: Vec<OpenFgaTupleKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_duplicate: Option<&'static str>,
}

#[derive(Debug, Serialize)]
struct OpenFgaTupleDeleteBucket {
    tuple_keys: Vec<OpenFgaTupleKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_missing: Option<&'static str>,
}

#[derive(Debug, Serialize)]
struct OpenFgaWritePayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    authorization_model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    writes: Option<OpenFgaTupleWriteBucket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deletes: Option<OpenFgaTupleDeleteBucket>,
}

#[derive(Debug, Deserialize)]
struct OpenFgaCheckResponse {
    allowed: bool,
}

/// Fail-closed async HTTP/1.1 client for OpenFGA `/stores/{store_id}/check` and `/write`.
#[derive(Debug, Clone)]
pub struct HttpOpenFgaClient {
    host_port: String,
    base_path: String,
    store_id: String,
    authorization_model_id: Option<String>,
    timeout: Duration,
}

impl HttpOpenFgaClient {
    /// Parses an HTTP OpenFGA base URL (`http://host:port[/prefix]`) and validates store config.
    pub fn new(config: OpenFgaConfig, request_timeout: Duration) -> Result<Self, BffDomainError> {
        let store_id = config.store_id.trim();
        if store_id.is_empty()
            || !store_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(BffDomainError::InvalidResourceId);
        }

        let trimmed = config.api_url.trim().trim_end_matches('/');
        let rest = trimmed
            .strip_prefix("http://")
            .ok_or(BffDomainError::AuthzUnavailable)?;
        let (host_port, base_path) = match rest.split_once('/') {
            Some((hp, path)) => (hp.to_owned(), format!("/{}", path.trim_matches('/'))),
            None => (rest.to_owned(), String::new()),
        };
        if host_port.is_empty() {
            return Err(BffDomainError::AuthzUnavailable);
        }

        Ok(Self {
            host_port,
            base_path,
            store_id: store_id.to_owned(),
            authorization_model_id: config.authorization_model_id,
            timeout: request_timeout,
        })
    }

    async fn post_json(&self, path: &str, body_bytes: &[u8]) -> Result<Vec<u8>, BffDomainError> {
        let full_path = format!("{}{path}", self.base_path);
        let request_head = format!(
            "POST {full_path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.host_port,
            body_bytes.len()
        );

        let host_port = self.host_port.clone();
        let req_timeout = self.timeout;

        let raw = timeout(req_timeout, async move {
            let mut stream = TcpStream::connect(&host_port).await?;
            stream.write_all(request_head.as_bytes()).await?;
            stream.write_all(body_bytes).await?;
            stream.flush().await?;
            let mut buf = Vec::with_capacity(1024);
            stream.read_to_end(&mut buf).await?;
            Ok::<Vec<u8>, std::io::Error>(buf)
        })
        .await
        .map_err(|_| BffDomainError::AuthzUnavailable)?
        .map_err(|_| BffDomainError::AuthzUnavailable)?;

        let header_end = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or(BffDomainError::AuthzUnavailable)?;
        let header_str = std::str::from_utf8(&raw[..header_end])
            .map_err(|_| BffDomainError::AuthzUnavailable)?;
        let status_line = header_str
            .lines()
            .next()
            .ok_or(BffDomainError::AuthzUnavailable)?;
        let status_code: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or(BffDomainError::AuthzUnavailable)?;

        if !(200..300).contains(&status_code) {
            return Err(BffDomainError::AuthzUnavailable);
        }

        let body_slice = &raw[header_end + 4..];
        if header_str
            .to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
        {
            decode_chunked_body(body_slice)
        } else {
            Ok(body_slice.to_vec())
        }
    }

    async fn check_relation(
        &self,
        subject_user_id: &str,
        relation: &str,
        object: &AuthzObject,
        options: &AuthzCheckOptions,
    ) -> Result<bool, BffDomainError> {
        let req = OpenFgaCheckRequest::new(subject_user_id, relation, object, options.clone());
        let payload = OpenFgaWireCheckPayload {
            tuple_key: OpenFgaTupleKey {
                user: req.user,
                relation: req.relation,
                object: req.object,
                condition: None,
            },
            consistency: req.consistency,
            authorization_model_id: self.authorization_model_id.clone(),
            contextual_tuples: if req.contextual_tuples.is_empty() {
                None
            } else {
                Some(OpenFgaContextualTuples {
                    tuple_keys: req.contextual_tuples,
                })
            },
            context: req
                .current_time
                .map(|current_time| OpenFgaTimeContext { current_time }),
        };

        let json_bytes =
            serde_json::to_vec(&payload).map_err(|_| BffDomainError::AuthzUnavailable)?;
        let resp_bytes = self
            .post_json(&format!("/stores/{}/check", self.store_id), &json_bytes)
            .await?;
        let parsed: OpenFgaCheckResponse =
            serde_json::from_slice(&resp_bytes).map_err(|_| BffDomainError::AuthzUnavailable)?;
        Ok(parsed.allowed)
    }
}

fn decode_chunked_body(mut input: &[u8]) -> Result<Vec<u8>, BffDomainError> {
    let mut out = Vec::new();
    loop {
        let crlf = input
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or(BffDomainError::AuthzUnavailable)?;
        let size_str = std::str::from_utf8(&input[..crlf])
            .map_err(|_| BffDomainError::AuthzUnavailable)?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size =
            usize::from_str_radix(size_str, 16).map_err(|_| BffDomainError::AuthzUnavailable)?;
        input = &input[crlf + 2..];
        if size == 0 {
            break;
        }
        if input.len() < size + 2 {
            return Err(BffDomainError::AuthzUnavailable);
        }
        out.extend_from_slice(&input[..size]);
        input = &input[size + 2..];
    }
    Ok(out)
}

#[async_trait::async_trait]
impl AuthzClient for HttpOpenFgaClient {
    async fn evaluate_capabilities(
        &self,
        _tenant_id: TenantId,
        subject_user_id: &str,
        object: &AuthzObject,
        options: AuthzCheckOptions,
    ) -> Result<CapabilityVector, BffDomainError> {
        let (v, e, d, s) = tokio::join!(
            self.check_relation(subject_user_id, "can_view", object, &options),
            self.check_relation(subject_user_id, "can_edit", object, &options),
            self.check_relation(subject_user_id, "can_delete", object, &options),
            self.check_relation(subject_user_id, "can_share", object, &options),
        );
        Ok(CapabilityVector {
            can_view: v?,
            can_edit: e?,
            can_delete: d?,
            can_share: s?,
        })
    }

    async fn write_shift_tuple(
        &self,
        tenant_id: TenantId,
        shift_id: &str,
        subject_user_id: &str,
        relation: &str,
        shift_start_rfc3339: &str,
        duration_str: &str,
    ) -> Result<(), BffDomainError> {
        let shift_obj = AuthzObject::parse("shift", shift_id)?.as_fga_object();
        let payload = OpenFgaWritePayload {
            authorization_model_id: self.authorization_model_id.clone(),
            writes: Some(OpenFgaTupleWriteBucket {
                tuple_keys: vec![
                    OpenFgaTupleKey {
                        user: format!("tenant:{tenant_id}"),
                        relation: "tenant".to_owned(),
                        object: shift_obj.clone(),
                        condition: None,
                    },
                    OpenFgaTupleKey {
                        user: subject_user_id.to_owned(),
                        relation: relation.to_owned(),
                        object: shift_obj,
                        condition: Some(OpenFgaRelationshipCondition {
                            name: "active_shift_window",
                            context: OpenFgaShiftConditionContext {
                                shift_start: shift_start_rfc3339.to_owned(),
                                shift_duration: duration_str.to_owned(),
                            },
                        }),
                    },
                ],
                on_duplicate: Some("ignore"),
            }),
            deletes: None,
        };
        let bytes = serde_json::to_vec(&payload).map_err(|_| BffDomainError::AuthzUnavailable)?;
        self.post_json(&format!("/stores/{}/write", self.store_id), &bytes)
            .await?;
        Ok(())
    }

    async fn delete_shift_tuple(
        &self,
        _tenant_id: TenantId,
        shift_id: &str,
        subject_user_id: &str,
        relation: &str,
    ) -> Result<(), BffDomainError> {
        let shift_obj = AuthzObject::parse("shift", shift_id)?.as_fga_object();
        let payload = OpenFgaWritePayload {
            authorization_model_id: self.authorization_model_id.clone(),
            writes: None,
            deletes: Some(OpenFgaTupleDeleteBucket {
                tuple_keys: vec![OpenFgaTupleKey {
                    user: subject_user_id.to_owned(),
                    relation: relation.to_owned(),
                    object: shift_obj,
                    condition: None,
                }],
                on_missing: Some("ignore"),
            }),
        };
        let bytes = serde_json::to_vec(&payload).map_err(|_| BffDomainError::AuthzUnavailable)?;
        self.post_json(&format!("/stores/{}/write", self.store_id), &bytes)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::HttpOpenFgaClient;
    use crate::{
        domain::{AuthzCheckOptions, AuthzClient, AuthzObject, BffDomainError, TenantId},
        infrastructure::{OpenFgaCheckRequest, OpenFgaConfig},
    };

    #[tokio::test]
    async fn openfga_http_client_fails_closed_on_unreachable_store() {
        let client = HttpOpenFgaClient::new(
            OpenFgaConfig {
                api_url: "http://127.0.0.1:1".to_owned(),
                store_id: "01JTESTSTORE".to_owned(),
                authorization_model_id: None,
            },
            Duration::from_millis(150),
        )
        .expect("valid config");

        let res = client
            .evaluate_capabilities(
                TenantId::parse("11111111-1111-4111-8111-111111111111").expect("tenant"),
                "user:nurse_elena",
                &AuthzObject::parse("patient_chart", "pt-101").expect("object"),
                AuthzCheckOptions::higher_consistency(),
            )
            .await;
        assert!(matches!(res, Err(BffDomainError::AuthzUnavailable)));
    }

    #[tokio::test]
    async fn sign_out_forces_higher_consistency_check_payload() {
        let req = OpenFgaCheckRequest::new(
            "user:nurse_elena",
            "can_edit",
            &AuthzObject::parse("patient_chart", "pt-101").expect("object"),
            AuthzCheckOptions::higher_consistency(),
        );
        assert_eq!(req.consistency, "HIGHER_CONSISTENCY");
    }

    #[tokio::test]
    async fn openfga_http_client_evaluates_capabilities_and_writes_shift_tuples() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            for _ in 0..5 {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.expect("read");
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = if req.contains("/write") {
                    "{}".to_owned()
                } else if req.contains("\"can_view\"") || req.contains("\"can_edit\"") {
                    r#"{"allowed":true}"#.to_owned()
                } else {
                    r#"{"allowed":false}"#.to_owned()
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(resp.as_bytes()).await.expect("write");
            }
        });

        let client = HttpOpenFgaClient::new(
            OpenFgaConfig {
                api_url: format!("http://{addr}"),
                store_id: "01JTESTSTORE".to_owned(),
                authorization_model_id: None,
            },
            Duration::from_secs(2),
        )
        .expect("client");

        let tenant_id = TenantId::parse("11111111-1111-4111-8111-111111111111").expect("tenant");
        let caps = client
            .evaluate_capabilities(
                tenant_id,
                "user:nurse_elena",
                &AuthzObject::parse("patient_chart", "pt-101").expect("obj"),
                AuthzCheckOptions::higher_consistency(),
            )
            .await
            .expect("caps");
        assert!(caps.can_view);
        assert!(caps.can_edit);
        assert!(!caps.can_delete);
        assert!(!caps.can_share);

        client
            .write_shift_tuple(
                tenant_id,
                "shift-ms1-0700",
                "user:nurse_elena",
                "clinician",
                "2026-12-14T07:00:00Z",
                "28800s",
            )
            .await
            .expect("write shift tuple");

        server.await.expect("server");
    }

    #[tokio::test]
    async fn openfga_wire_payloads_include_current_time_on_duplicate_and_on_missing() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured_srv = std::sync::Arc::clone(&captured);

        let server = tokio::spawn(async move {
            for _ in 0..6 {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.expect("read");
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.contains("/write") {
                    "{}"
                } else {
                    r#"{"allowed":true}"#
                };
                captured_srv.lock().expect("lock").push(req);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(resp.as_bytes()).await.expect("write");
            }
        });

        let client = HttpOpenFgaClient::new(
            OpenFgaConfig {
                api_url: format!("http://{addr}"),
                store_id: "01JTESTSTORE".to_owned(),
                authorization_model_id: None,
            },
            Duration::from_secs(2),
        )
        .expect("client");

        let tenant_id = TenantId::parse("11111111-1111-4111-8111-111111111111").expect("tenant");
        let _ = client
            .evaluate_capabilities(
                tenant_id,
                "user:nurse_elena",
                &AuthzObject::parse("patient_chart", "pt-101").expect("obj"),
                AuthzCheckOptions::higher_consistency(),
            )
            .await
            .expect("caps");
        client
            .write_shift_tuple(
                tenant_id,
                "shift-ms1-0700",
                "user:nurse_elena",
                "clinician",
                "2026-12-14T07:00:00Z",
                "28800s",
            )
            .await
            .expect("write");
        client
            .delete_shift_tuple(tenant_id, "shift-ms1-0700", "user:nurse_elena", "clinician")
            .await
            .expect("delete");
        server.await.expect("server");

        let reqs = captured.lock().expect("lock");
        let check_reqs: Vec<&String> = reqs.iter().filter(|r| r.contains("/check")).collect();
        assert_eq!(check_reqs.len(), 4);
        assert!(check_reqs.iter().all(|r| r.contains("\"current_time\"")));

        let write_req = reqs
            .iter()
            .find(|r| r.contains("\"writes\""))
            .expect("write req");
        assert!(write_req.contains("\"on_duplicate\":\"ignore\""));

        let delete_req = reqs
            .iter()
            .find(|r| r.contains("\"deletes\""))
            .expect("delete req");
        assert!(delete_req.contains("\"on_missing\":\"ignore\""));
    }
}
