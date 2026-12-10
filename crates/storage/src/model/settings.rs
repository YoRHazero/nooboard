use super::{MAX_TEXT_BYTES, text};
use crate::{Error, Result};
use std::collections::HashSet;

#[derive(Clone, PartialEq, Eq)]
pub struct Setting {
    pub key: String,
    /// Opaque UTF-8 application document; storage does not interpret its contents.
    pub value: String,
}
impl std::fmt::Debug for Setting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setting")
            .field("key", &self.key)
            .field("bytes", &self.value.len())
            .finish()
    }
}
#[derive(Clone, Debug, Default)]
pub struct SettingsChanges {
    pub put: Vec<Setting>,
    pub delete: Vec<String>,
}
pub(crate) fn validate_key(key: &str) -> Result<()> {
    text(key, 1..=256, "setting key")
}
pub(crate) fn validate_setting(key: &str, value: &str) -> Result<()> {
    validate_key(key)?;
    text(value, 0..=MAX_TEXT_BYTES, "setting value")
}
pub(crate) fn validate_batch_size(size: usize) -> Result<()> {
    if size > 1024 {
        return Err(Error::invalid("settings batch size"));
    }
    Ok(())
}
impl SettingsChanges {
    pub(crate) fn validate(&self) -> Result<()> {
        validate_batch_size(self.put.len().saturating_add(self.delete.len()))?;
        let mut keys = HashSet::new();
        for setting in &self.put {
            validate_setting(&setting.key, &setting.value)?;
            if !keys.insert(setting.key.as_str()) {
                return Err(Error::invalid("duplicate setting key"));
            }
        }
        for key in &self.delete {
            validate_key(key)?;
            if !keys.insert(key.as_str()) {
                return Err(Error::invalid("duplicate setting key"));
            }
        }
        Ok(())
    }
}
