//! Composition root. Only local storage and Noop analysis are wired.
use std::{path::Path, sync::Arc};
use vemi_app::{App, NoopAnalysis};
use vemi_core::{clock::SystemClock, error::Result};
use vemi_storage::Vault;
pub fn open(vault: impl AsRef<Path>) -> Result<App> {
    open_with_storage(vault).map(|(app, _)| app)
}

pub fn open_with_storage(vault: impl AsRef<Path>) -> Result<(App, Arc<Vault>)> {
    let storage = Arc::new(Vault::open(vault)?);
    let app = App::new(
        storage.clone(),
        Arc::new(NoopAnalysis),
        Arc::new(SystemClock),
    );
    Ok((app, storage))
}
