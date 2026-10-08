//! Markdown vault + rebuildable SQLite/FTS index. Adapted from Grigory's M0.
pub mod backup;
pub mod db;
pub mod diagnostics;
mod format;
mod generator;
mod pdf;
mod recovery;
mod vault;
pub use generator::generate_fixture;
pub use vault::Vault;
use vemi_core::{
    error::Result,
    id::Id,
    model::Material,
    ports::{Capture, Change, MaterialRepository},
};
impl MaterialRepository for Vault {
    fn capture(&self, input: Capture) -> Result<Material> {
        match input {
            Capture::Text { metadata, body } => self.capture_text(metadata, body),
            Capture::Url {
                metadata,
                url,
                body,
            } => self.capture_url(metadata, url, body),
            Capture::File { metadata, path } => self.capture_file(metadata, &path),
        }
    }
    fn create_task(&self, title: String, due: Option<chrono::NaiveDate>) -> Result<Material> {
        Vault::create_task(self, title, due)
    }
    fn get(&self, id: Id) -> Result<Material> {
        Vault::get(self, id)
    }
    fn list(&self, offset: u32, limit: u32, memory_only: bool) -> Result<Vec<Material>> {
        Vault::list(self, offset, limit, memory_only)
    }
    fn search(&self, query: &str, limit: u32) -> Result<Vec<Material>> {
        Vault::search(self, query, limit)
    }
    fn inbox(&self, offset: u32, limit: u32) -> Result<Vec<Material>> {
        self.list_filtered(offset, limit, false, true)
    }
    fn list_tasks(&self) -> Result<Vec<Material>> {
        let inner = self.inner.lock();
        inner.refresh()?;
        let conn = inner.db.lock();
        let mut stmt = conn
            .prepare("SELECT snapshot FROM materials WHERE deleted_at IS NULL ORDER BY id DESC")
            .map_err(sql_error)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(sql_error)?;
        let mut materials = Vec::new();
        for row in rows {
            let material: Material = serde_json::from_str(&row.map_err(sql_error)?)
                .map_err(|_| vemi_core::error::DomainError::Corrupt)?;
            if material.confirmed.is_some()
                && material
                    .actions
                    .iter()
                    .any(|action| action.kind == vemi_core::model::ActionKind::Task)
            {
                materials.push(material);
            }
        }
        Ok(materials)
    }
    fn read_original(&self, id: Id) -> Result<Vec<u8>> {
        Vault::read_original(self, id)
    }
    fn change(&self, id: Id, expected: u32, change: Change) -> Result<Material> {
        let label = match &change {
            Change::Metadata(_) => "metadata",
            Change::Confirm { .. } => "confirm",
            Change::Analysis(_) => "analysis",
            Change::Policy(_) => "policy",
            Change::Delete(_) => "soft_delete",
            Change::TaskUpdate { .. } => "task_update",
        };
        self.mutate(id, expected, label, |m| {
            match change {
                Change::Metadata(metadata) => {
                    m.metadata = metadata.clone();
                    if let Some(memory) = &mut m.confirmed {
                        memory.metadata = metadata;
                    }
                }
                Change::Confirm { memory, actions } => {
                    m.metadata = memory.metadata.clone();
                    m.confirmed = Some(memory);
                    m.actions = actions;
                }
                Change::Analysis(analysis) => m.analysis = analysis,
                Change::Policy(policy) => m.policy = policy,
                Change::Delete(at) => m.deleted_at = Some(at),
                Change::TaskUpdate {
                    action_id,
                    status,
                    due,
                } => {
                    let action = m
                        .actions
                        .iter_mut()
                        .find(|action| action.id == action_id)
                        .ok_or(vemi_core::error::DomainError::NotFound)?;
                    if action.kind != vemi_core::model::ActionKind::Task {
                        return Err(vemi_core::error::DomainError::Invalid(
                            "Действие не является задачей".into(),
                        ));
                    }
                    if let Some(status) = status {
                        action.status = status;
                    }
                    if let Some(due) = due {
                        action.due = due;
                    }
                }
            };
            Ok(())
        })
    }
}
