//! Composition root. Local storage plus the local rules analysis provider (no network).
use std::{path::Path, sync::Arc};
use vemi_app::{App, RulesAnalysis};
use vemi_core::{
    clock::SystemClock,
    error::Result,
    ports::{AnalysisProvider, Clock},
};
use vemi_storage::Vault;
pub fn open(vault: impl AsRef<Path>) -> Result<App> {
    open_with_storage(vault).map(|(app, _)| app)
}

pub fn open_with_storage(vault: impl AsRef<Path>) -> Result<(App, Arc<Vault>)> {
    let storage = Arc::new(Vault::open(vault)?);
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let analysis: Arc<dyn AnalysisProvider> = Arc::new(RulesAnalysis::new(clock.clone()));
    let app = App::new(storage.clone(), analysis, clock);
    Ok((app, storage))
}
