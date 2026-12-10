use super::Material;
use crate::{Error, Result, SealedSecret, SecretBytes, SecretContext};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit, Payload},
};
use hkdf::Hkdf;
use ring::rand::{SecureRandom, SystemRandom};
use sha2::Sha256;
use zeroize::Zeroizing;

impl Material {
    fn cipher(&self, context: &SecretContext) -> Result<XChaCha20Poly1305> {
        let derivation =
            Hkdf::<Sha256>::new(Some(b"nooboard.identity.local-secrets.v1"), &self.pkcs8);
        let purpose = context.purpose.as_bytes();
        let length = (purpose.len() as u64).to_be_bytes();
        let info: [&[u8]; 3] = [b"nooboard.identity.encryption-key.v1", &length, purpose];
        let mut key = Zeroizing::new([0u8; 32]);
        derivation
            .expand_multi_info(&info, key.as_mut())
            .map_err(|_| Error::Encryption)?;
        Ok(XChaCha20Poly1305::new((&*key).into()))
    }
    pub(crate) fn seal(
        &self,
        context: SecretContext,
        plaintext: SecretBytes,
    ) -> Result<SealedSecret> {
        let mut nonce = [0u8; 24];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| Error::Encryption)?;
        let ciphertext = self
            .cipher(&context)?
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plaintext.expose_secret(),
                    aad: &binding(&context),
                },
            )
            .map_err(|_| Error::Encryption)?;
        Ok(SealedSecret {
            version: 1,
            nonce,
            ciphertext,
        })
    }
    pub(crate) fn open_v1(
        &self,
        context: SecretContext,
        nonce: [u8; 24],
        ciphertext: Vec<u8>,
    ) -> Result<SecretBytes> {
        self.cipher(&context)?
            .decrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &ciphertext,
                    aad: &binding(&context),
                },
            )
            .map(SecretBytes::new)
            .map_err(|_| Error::Authentication)
    }
}
fn binding(context: &SecretContext) -> Vec<u8> {
    let mut aad = b"nooboard.identity.sealed-secret.v1".to_vec();
    aad.extend_from_slice(&(context.purpose.len() as u64).to_be_bytes());
    aad.extend_from_slice(context.purpose.as_bytes());
    aad.extend_from_slice(&(context.associated_data.len() as u64).to_be_bytes());
    aad.extend_from_slice(&context.associated_data);
    aad
}
