//! Markdown vault + rebuildable SQLite/FTS index. Adapted from Grigory's M0.
pub mod backup;
pub mod db;
pub mod diagnostics;
mod editor_recovery;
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
    ports::{Capture, Change, EditorDocument, EditorRecoveryDraft, MaterialRepository},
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
    fn get(&self, id: Id) -> Result<Material> {
        Vault::get(self, id)
    }
    fn editor_document(&self, id: Id) -> Result<EditorDocument> {
        Vault::editor_document(self, id)
    }
    fn edit_body(
        &self,
        id: Id,
        expected_revision: u32,
        expected_source_token: &str,
        body: String,
    ) -> Result<EditorDocument> {
        Vault::edit_body(self, id, expected_revision, expected_source_token, body)
    }
    fn save_editor_recovery_draft(
        &self,
        id: Id,
        base_revision: u32,
        base_source_token: &str,
        edit_sequence: u32,
        body: String,
    ) -> Result<EditorRecoveryDraft> {
        Vault::save_editor_recovery_draft(
            self,
            id,
            base_revision,
            base_source_token,
            edit_sequence,
            body,
        )
    }
    fn editor_recovery_draft(&self, id: Id) -> Result<Option<EditorRecoveryDraft>> {
        Vault::editor_recovery_draft(self, id)
    }
    fn delete_editor_recovery_draft(
        &self,
        id: Id,
        expected_edit_sequence: u32,
        expected_draft_token: &str,
    ) -> Result<bool> {
        Vault::delete_editor_recovery_draft(self, id, expected_edit_sequence, expected_draft_token)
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
            };
            Ok(())
        })
    }
}
