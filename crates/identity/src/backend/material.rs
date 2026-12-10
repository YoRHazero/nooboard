use crate::{Error, PublicIdentity, Result, SignatureScheme};
use rustls::{
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    sign::{CertifiedKey, SigningKey},
};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use zeroize::Zeroizing;

pub(crate) struct Material {
    certificate: Vec<u8>,
    pub(super) pkcs8: Zeroizing<Vec<u8>>,
    signing_key: Arc<dyn SigningKey>,
}
impl SignatureScheme {
    pub(super) fn rustls(self) -> rustls::SignatureScheme {
        match self {
            Self::EcdsaP256Sha256 => rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            Self::EcdsaP384Sha384 => rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
            Self::Ed25519 => rustls::SignatureScheme::ED25519,
            Self::RsaPssSha256 => rustls::SignatureScheme::RSA_PSS_SHA256,
            Self::RsaPssSha384 => rustls::SignatureScheme::RSA_PSS_SHA384,
            Self::RsaPssSha512 => rustls::SignatureScheme::RSA_PSS_SHA512,
        }
    }
}
impl Material {
    pub(crate) fn generate() -> Result<Self> {
        // Keep the existing key algorithm and certificate generation policy.
        let generated = rcgen::generate_simple_self_signed(vec!["nooboard.local".into()])
            .map_err(|_| Error::InvalidIdentity)?;
        Self::new(
            generated.cert.der().to_vec(),
            generated.signing_key.serialize_der(),
        )
    }
    fn new(certificate: Vec<u8>, pkcs8: Vec<u8>) -> Result<Self> {
        let pkcs8 = Zeroizing::new(pkcs8);
        let der = PrivatePkcs8KeyDer::from(pkcs8.as_slice()).into();
        let key = rustls::crypto::ring::sign::any_supported_type(&der)
            .map_err(|_| Error::InvalidIdentity)?;
        let certified = CertifiedKey::new(vec![CertificateDer::from(certificate.clone())], key);
        certified.keys_match().map_err(|_| Error::InvalidIdentity)?;
        Ok(Self {
            certificate,
            pkcs8,
            signing_key: certified.key,
        })
    }
    pub(crate) fn public(&self) -> Result<PublicIdentity> {
        let der = CertificateDer::from(self.certificate.as_slice());
        let parsed = rustls::server::ParsedCertificate::try_from(&der)
            .map_err(|_| Error::InvalidIdentity)?;
        let signature_schemes = [
            SignatureScheme::EcdsaP256Sha256,
            SignatureScheme::EcdsaP384Sha384,
            SignatureScheme::Ed25519,
            SignatureScheme::RsaPssSha256,
            SignatureScheme::RsaPssSha384,
            SignatureScheme::RsaPssSha512,
        ]
        .into_iter()
        .filter(|scheme| self.signing_key.choose_scheme(&[scheme.rustls()]).is_some())
        .collect::<Vec<_>>();
        if signature_schemes.is_empty() {
            return Err(Error::UnsupportedSignature);
        }
        Ok(PublicIdentity {
            id: hex::encode(Sha256::digest(parsed.subject_public_key_info())),
            fingerprint: hex::encode(Sha256::digest(&self.certificate)),
            certificate: self.certificate.clone(),
            signature_schemes,
        })
    }
    pub(crate) fn sign(&self, scheme: SignatureScheme, message: &[u8]) -> Result<Vec<u8>> {
        self.signing_key
            .choose_scheme(&[scheme.rustls()])
            .ok_or(Error::UnsupportedSignature)?
            .sign(message)
            .map_err(|_| Error::Signing)
    }
    /// Unchanged v1 credential bytes: big-endian certificate length, DER cert, PKCS#8 key.
    #[cfg(any(feature = "native-credentials", test))]
    pub(crate) fn export_secret(&self) -> Zeroizing<Vec<u8>> {
        let mut secret = Zeroizing::new((self.certificate.len() as u32).to_be_bytes().to_vec());
        secret.extend_from_slice(&self.certificate);
        secret.extend_from_slice(&self.pkcs8);
        secret
    }
    #[cfg(any(feature = "native-credentials", test))]
    pub(crate) fn from_secret(secret: &[u8]) -> Result<Self> {
        let (length, body) = secret
            .split_first_chunk::<4>()
            .ok_or(Error::InvalidIdentity)?;
        let size = u32::from_be_bytes(*length) as usize;
        if secret.len() > 8192 || !(1..body.len()).contains(&size) {
            return Err(Error::InvalidIdentity);
        }
        let (certificate, pkcs8) = body.split_at(size);
        Self::new(certificate.to_vec(), pkcs8.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SecretBytes, SecretContext};

    #[test]
    fn legacy_credential_bytes_preserve_identity_signature_and_encryption_across_reload() {
        // Construct the pre-migration format without using Material::export_secret.
        let generated = rcgen::generate_simple_self_signed(vec!["nooboard.local".into()]).unwrap();
        let certificate = generated.cert.der();
        let mut legacy = Zeroizing::new((certificate.len() as u32).to_be_bytes().to_vec());
        legacy.extend_from_slice(certificate);
        legacy.extend_from_slice(&generated.signing_key.serialize_der());
        let material = Material::from_secret(&legacy).unwrap();
        assert_eq!(&*material.export_secret(), &*legacy);
        let public = material.public().unwrap();
        assert_eq!(public.certificate, certificate.as_ref());
        assert_eq!(public.fingerprint, hex::encode(Sha256::digest(certificate)));
        let parsed = rustls::server::ParsedCertificate::try_from(certificate).unwrap();
        assert_eq!(
            public.id,
            hex::encode(Sha256::digest(parsed.subject_public_key_info()))
        );
        let signature = material
            .sign(SignatureScheme::EcdsaP256Sha256, b"legacy TLS signature")
            .unwrap();
        ring::signature::UnparsedPublicKey::new(
            &ring::signature::ECDSA_P256_SHA256_ASN1,
            generated.signing_key.public_key_raw(),
        )
        .verify(b"legacy TLS signature", &signature)
        .unwrap();
        let binding = SecretContext {
            purpose: "terminal.ssh-auth".into(),
            associated_data: b"config/field/v1".to_vec(),
        };
        let sealed = material
            .seal(
                binding.clone(),
                SecretBytes::new(b"retained secret".to_vec()),
            )
            .unwrap();
        drop(material);
        let restored = Material::from_secret(&legacy).unwrap();
        assert_eq!(restored.public().unwrap(), public);
        assert_eq!(
            restored
                .open_v1(binding.clone(), sealed.nonce, sealed.ciphertext.clone())
                .unwrap()
                .expose_secret(),
            b"retained secret"
        );
        // Reissuing only the public certificate does not change the encryption root or device ID.
        let reissued = rcgen::CertificateParams::new(vec!["different-name.local".into()])
            .unwrap()
            .self_signed(&generated.signing_key)
            .unwrap();
        let material = Material::new(
            reissued.der().to_vec(),
            generated.signing_key.serialize_der(),
        )
        .unwrap();
        assert_eq!(material.public().unwrap().id, public.id);
        assert_eq!(
            material
                .open_v1(binding, sealed.nonce, sealed.ciphertext)
                .unwrap()
                .expose_secret(),
            b"retained secret"
        );
    }

    #[test]
    fn opens_a_fixed_v1_envelope_with_its_original_pkcs8_bytes() {
        // Synthetic P-384 PKCS#8. The vector uses RFC 5869 and the persisted v1 field encoding.
        let pkcs8 = hex::decode(concat!(
            "3081b6020100301006072a8648ce3d020106052b8104002204819e30819b0201",
            "01043010d88b288f2ed2abdb105f588d4106679798261d01ecbcd52bfd98482c",
            "fcfa415bf6ea8029512ae6a23117512e0fad74a164036200043830445e71f6b9",
            "144af6ab41e4aa824b32a7274cfd8e26af6a53d4f3a44b1b876d65eebb9624a4",
            "d95a6217465b4761f7b4e05bd6b80f9bda28510a7ca2df1231f12a12025c8c9a",
            "150446fd419be8d2de3e6ad1d6b86ac81d23d92ee9c210a6d1",
        ))
        .unwrap();
        let key = rcgen::KeyPair::try_from(pkcs8.as_slice()).unwrap();
        let certificate = rcgen::CertificateParams::default()
            .self_signed(&key)
            .unwrap();
        let material = Material::new(certificate.der().to_vec(), pkcs8).unwrap();
        let context = SecretContext {
            purpose: "fixture.v1".into(),
            associated_data: b"record\0field".to_vec(),
        };
        let ciphertext =
            hex::decode("b55492b66d713b5c54dd86f33c1a5691291ccb421a8e4b0a38e55e54d161").unwrap();
        let plaintext = material.open_v1(context, [0x42; 24], ciphertext).unwrap();
        assert_eq!(plaintext.expose_secret(), b"legacy fixture");
    }
}
