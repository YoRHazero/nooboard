use crate::{Settings, configuration::domain::model::Configuration, contracts::PortFuture};
pub(crate) trait ConfigurationRepository: Send + Sync {
    fn load(&self, defaults: Settings) -> PortFuture<'_, Configuration>;
    fn save<'a>(&'a self, configuration: &'a Configuration) -> PortFuture<'a, ()>;
}
