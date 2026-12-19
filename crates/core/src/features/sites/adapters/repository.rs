use crate::{
    Error, Result,
    contracts::PortFuture,
    features::sites::{domain::config::Catalog, ports::repository::Repository},
};
use nooboard_storage::{MAX_TEXT_BYTES, Setting, SettingsChanges, Storage};

pub(crate) const KEY: &str = "core.sites.configuration";
pub(super) struct SettingsRepository(pub Storage);

fn encode(catalog: &Catalog) -> Result<String> {
    let text = serde_json::to_string(catalog).map_err(|_| Error::Configuration)?;
    if text.len() > MAX_TEXT_BYTES {
        return Err(Error::Configuration);
    }
    Ok(text)
}

impl Repository for SettingsRepository {
    fn load(&self) -> PortFuture<'_, Catalog> {
        Box::pin(async move {
            let catalog: Catalog = match self.0.settings().get(KEY).await? {
                None => Catalog::default(),
                Some(raw) => serde_json::from_str(&raw).map_err(|_| Error::Configuration)?,
            };
            catalog.validate()?;
            Ok(catalog)
        })
    }

    fn check_size(&self, candidate: &Catalog) -> Result<()> {
        encode(candidate).map(drop)
    }

    fn save<'a>(&'a self, candidate: &'a Catalog) -> PortFuture<'a, ()> {
        Box::pin(async move {
            self.0
                .settings()
                .apply(SettingsChanges {
                    put: vec![Setting {
                        key: KEY.into(),
                        value: encode(candidate)?,
                    }],
                    delete: vec![],
                })
                .await?;
            Ok(())
        })
    }
}
