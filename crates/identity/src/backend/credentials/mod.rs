use crate::{Result, backend::Material};
#[cfg(feature = "native-credentials")]
mod native;

#[cfg(feature = "native-credentials")]
pub(super) use native::load;
#[cfg(not(feature = "native-credentials"))]
pub(super) fn load(_: &str, _: &crate::IdentityOptions) -> Result<Material> {
    Err(crate::Error::UnsupportedStorage)
}

// Only a genuinely absent credential permits creation. Corruption, denied access and
// failed persistence must not silently change the device's identity.
#[cfg(any(feature = "native-credentials", test))]
fn load_or_create(
    read: impl FnOnce() -> Result<Option<zeroize::Zeroizing<Vec<u8>>>>,
    write: impl FnOnce(&[u8]) -> Result<()>,
) -> Result<Material> {
    if let Some(secret) = read()? {
        return Material::from_secret(&secret);
    }
    let identity = Material::generate()?;
    write(&identity.export_secret())?;
    Ok(identity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use zeroize::Zeroizing;

    #[test]
    fn denied_corrupt_or_unsaved_credentials_never_fall_back_to_a_new_identity() {
        assert!(matches!(
            load_or_create(|| Err(Error::Credentials), |_| panic!("must not write")),
            Err(Error::Credentials)
        ));
        assert!(
            load_or_create(
                || Ok(Some(Zeroizing::new(vec![0; 16]))),
                |_| panic!("must not overwrite")
            )
            .is_err()
        );
        assert!(matches!(
            load_or_create(|| Ok(None), |_| Err(Error::Credentials)),
            Err(Error::Credentials)
        ));
    }
}
