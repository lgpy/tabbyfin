//! The plugins the server has installed, which an integration's status reads.

use crate::client::Query;
use crate::models::InstalledPlugin;
use crate::{Client, Result};

impl Client {
    /// Every plugin the server has installed, with the status each is in. This is an
    /// administrator's endpoint: an account without the right gets [`crate::Error::Forbidden`],
    /// so a caller that isn't one can't tell an installed plugin from a missing one.
    pub async fn installed_plugins(&self) -> Result<Vec<InstalledPlugin>> {
        self.get("/Plugins", &Query::new()).await
    }
}
