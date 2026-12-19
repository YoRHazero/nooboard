mod engine;
pub(crate) mod repository;

use super::{
    application::{Runtime, service::SitesFeatureService},
    domain::views::SitesAvailability,
};
use nooboard_sites::{SitesOptions, SitesService};
use std::{path::PathBuf, sync::Arc};

pub(crate) async fn create(
    storage: nooboard_storage::Storage,
    root: Option<PathBuf>,
) -> SitesFeatureService {
    let Some(root) = root else {
        return SitesFeatureService::inactive(SitesAvailability::Disabled);
    };
    let Ok(owner) = SitesService::start(SitesOptions::new(root)).await else {
        return SitesFeatureService::inactive(SitesAvailability::Unavailable);
    };
    let engine = Arc::new(owner.handle());
    let repository = Arc::new(repository::SettingsRepository(storage));
    Runtime::launch(repository, engine, Box::new(owner)).await
}
