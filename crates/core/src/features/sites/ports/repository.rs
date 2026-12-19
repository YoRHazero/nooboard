use crate::{Result, contracts::PortFuture, features::sites::domain::config::Catalog};
pub(crate) trait Repository: Send + Sync {
    fn load(&self) -> PortFuture<'_, Catalog>;
    fn check_size(&self, candidate: &Catalog) -> Result<()>;
    fn save<'a>(&'a self, candidate: &'a Catalog) -> PortFuture<'a, ()>;
}
