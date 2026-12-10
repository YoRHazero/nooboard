use super::{
    domain::{Language, Patch, Preferences, State},
    ports::{PreferenceRepository, SystemLocale},
};
use crate::error::{Error, Result};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;
struct Stored {
    value: Preferences,
    failed: bool,
}
pub struct PreferenceService {
    stored: Mutex<Stored>,
    repository: Arc<dyn PreferenceRepository>,
    locale: Arc<dyn SystemLocale>,
    supported: bool,
    state: watch::Sender<State>,
}
impl PreferenceService {
    pub fn load(
        repository: Arc<dyn PreferenceRepository>,
        locale: Arc<dyn SystemLocale>,
        supported: bool,
    ) -> Self {
        let loaded = repository.load();
        let failed = loaded.is_err();
        let value = loaded.unwrap_or(Preferences {
            close_to_tray: false,
            language: None,
        });
        let state = Self::view(&value, failed, supported, locale.as_ref());
        Self {
            stored: Mutex::new(Stored { value, failed }),
            repository,
            locale,
            supported,
            state: watch::channel(state).0,
        }
    }
    fn view(
        value: &Preferences,
        failed: bool,
        _supported: bool,
        locale: &dyn SystemLocale,
    ) -> State {
        let language = value.language.unwrap_or_default();
        State {
            close_to_tray: value.close_to_tray && !failed,
            language,
            resolved_language: language.resolved(&locale.locale()).into(),
            failed,
        }
    }
    pub fn snapshot(&self) -> State {
        self.state.borrow().clone()
    }
    pub fn subscribe(&self) -> watch::Receiver<State> {
        self.state.subscribe()
    }
    pub fn update(&self, patch: Patch, legacy: Option<Language>) -> Result<State> {
        if !self.repository.available() {
            return Err(Error::Preferences);
        }
        if patch.close_to_tray.is_some() && !self.supported {
            return Err(Error::TrayUnsupported);
        }
        let mut stored = self.stored.lock().map_err(|_| Error::Preferences)?;
        let mut next = stored.value.clone();
        if let Some(value) = patch.close_to_tray {
            next.close_to_tray = value;
        }
        if let Some(value) = patch.language {
            next.language = Some(value);
        } else if next.language.is_none() {
            next.language = legacy;
        }
        if next.close_to_tray != stored.value.close_to_tray
            || next.language != stored.value.language
        {
            self.repository.save(&next)?;
            stored.value = next;
            stored.failed = false;
        }
        let state = Self::view(
            &stored.value,
            stored.failed,
            self.supported,
            self.locale.as_ref(),
        );
        self.state.send_replace(state.clone());
        Ok(state)
    }
}
