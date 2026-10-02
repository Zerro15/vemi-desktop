//! Composition root. Only local storage and Noop analysis are wired.
use std::{path::Path, sync::Arc};
use vemi_app::{App, NoopAnalysis};
use vemi_core::{clock::SystemClock, error::Result};
use vemi_storage::Vault;
pub fn open(vault: impl AsRef<Path>) -> Result<App> {
    Ok(App::new(
        Arc::new(Vault::open(vault)?),
        Arc::new(NoopAnalysis),
        Arc::new(SystemClock),
    ))
}
