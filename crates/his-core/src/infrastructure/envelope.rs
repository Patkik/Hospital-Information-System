//! Per-Tenant KEK / DEK Envelope Encryption (BYOK & Crypto-Shredding).

use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

use crate::domain::{CryptoError, EncryptedPayload, KmsProvider};

pub struct EnvelopeCipher<K: KmsProvider> {
    kms: K,
}

impl<K: KmsProvider> EnvelopeCipher<K> {
    pub fn new(kms: K) -> Self {
        Self { kms }
    }

    /// Encrypts PHI with a fresh per-operation DEK, wraps DEK with tenant KEK, and scrubs plaintext DEK.
    pub async fn encrypt_phi(
        &self,
        tenant_id: Uuid,
        plaintext_phi: &[u8],
        fresh_dek: &mut [u8; 32],
        nonce: [u8; 12],
        aead_encrypt: impl FnOnce(&[u8; 32], &[u8; 12], &[u8]) -> Result<Vec<u8>, CryptoError>,
    ) -> Result<EncryptedPayload, CryptoError> {
        let ciphertext = aead_encrypt(fresh_dek, &nonce, plaintext_phi)?;
        let (wrapped_dek, kek_version) = self.kms.wrap_dek(tenant_id, fresh_dek).await?;
        fresh_dek.zeroize(); // Scrub plaintext DEK immediately from memory
        Ok(EncryptedPayload {
            ciphertext,
            wrapped_dek,
            nonce,
            kek_version,
        })
    }

    pub async fn decrypt_phi(
        &self,
        tenant_id: Uuid,
        payload: &EncryptedPayload,
        aead_decrypt: impl FnOnce(&[u8; 32], &[u8; 12], &[u8]) -> Result<Vec<u8>, CryptoError>,
    ) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        let dek = self
            .kms
            .unwrap_dek(tenant_id, &payload.wrapped_dek, &payload.kek_version)
            .await?;
        let plaintext = aead_decrypt(&dek, &payload.nonce, &payload.ciphertext)?;
        Ok(Zeroizing::new(plaintext))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    struct FakeKms {
        revoked: bool,
    }

    #[async_trait]
    impl KmsProvider for FakeKms {
        async fn wrap_dek(
            &self,
            _tenant_id: Uuid,
            dek_plaintext: &[u8; 32],
        ) -> Result<(Vec<u8>, String), CryptoError> {
            Ok((dek_plaintext.to_vec(), "v1".to_owned()))
        }

        async fn unwrap_dek(
            &self,
            tenant_id: Uuid,
            wrapped_dek: &[u8],
            _kek_version: &str,
        ) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
            if self.revoked {
                return Err(CryptoError::KekUnavailable { tenant_id });
            }
            let mut key = [0u8; 32];
            key.copy_from_slice(&wrapped_dek[..32]);
            Ok(Zeroizing::new(key))
        }
    }

    #[tokio::test]
    async fn encrypt_phi_zeroizes_plaintext_dek() {
        let cipher = EnvelopeCipher::new(FakeKms { revoked: false });
        let tenant_id = Uuid::new_v4();
        let mut fresh_dek = [0xA5u8; 32];
        let nonce = [0x11u8; 12];

        let payload = cipher
            .encrypt_phi(
                tenant_id,
                b"sensitive-phi",
                &mut fresh_dek,
                nonce,
                |dek, _n, pt| {
                    Ok(pt
                        .iter()
                        .zip(dek.iter().cycle())
                        .map(|(b, k)| b ^ k)
                        .collect())
                },
            )
            .await
            .expect("encrypt_phi should succeed");

        assert_eq!(fresh_dek, [0u8; 32]);
        assert_eq!(payload.kek_version, "v1");
    }

    #[tokio::test]
    async fn decrypt_fails_closed_when_kek_revoked() {
        let active_cipher = EnvelopeCipher::new(FakeKms { revoked: false });
        let tenant_id = Uuid::new_v4();
        let mut fresh_dek = [0x5Au8; 32];
        let nonce = [0x22u8; 12];

        let payload = active_cipher
            .encrypt_phi(tenant_id, b"phi", &mut fresh_dek, nonce, |_dek, _n, pt| {
                Ok(pt.to_vec())
            })
            .await
            .expect("encrypt");

        let revoked_cipher = EnvelopeCipher::new(FakeKms { revoked: true });
        let res = revoked_cipher
            .decrypt_phi(tenant_id, &payload, |_dek, _n, ct| Ok(ct.to_vec()))
            .await;

        assert!(matches!(
            res,
            Err(CryptoError::KekUnavailable { tenant_id: tid }) if tid == tenant_id
        ));
    }
}
