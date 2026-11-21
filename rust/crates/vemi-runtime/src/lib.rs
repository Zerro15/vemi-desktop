//! Composition root. Local storage plus the local rules analysis provider (no network).
use std::{path::Path, sync::Arc};
use vemi_app::{App, RulesAnalysis};
pub use vemi_core::rules::TaskCalendar;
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
    open_with_storage_and_task_calendar(vault, TaskCalendar::Utc)
}

pub fn open_with_storage_and_task_calendar(
    vault: impl AsRef<Path>,
    task_calendar: TaskCalendar,
) -> Result<(App, Arc<Vault>)> {
    let storage = Arc::new(Vault::open(vault)?);
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let analysis: Arc<dyn AnalysisProvider> = Arc::new(RulesAnalysis::with_task_calendar(
        clock.clone(),
        task_calendar,
    ));
    let app = App::new(storage.clone(), analysis, clock);
    Ok((app, storage))
}
