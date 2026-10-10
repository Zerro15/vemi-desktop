//! Small I/O boundaries adapted from M0. No Telegram/cloud implementations.
use crate::{error::Result, id::Id};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}
pub trait HasId {
    fn id(&self) -> Id;
}
pub trait Repository<T>: Send + Sync {
    fn get(&self, id: Id) -> Result<Option<T>>;
    fn put(&self, value: &T) -> Result<()>;
    fn list(&self) -> Result<Vec<T>>;
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub material_id: Id,
    pub action: String,
    pub at: DateTime<Utc>,
}
pub trait AuditLog: Send + Sync {
    fn record(&self, entry: &AuditEntry) -> Result<()>;
}
pub trait UnitOfWork {
    fn transaction<T>(&self, f: &mut dyn FnMut() -> Result<T>) -> Result<T>;
}

use crate::model::{Analysis, DerivedAction, Material, Memory, Metadata, Policy};
use std::path::PathBuf;
#[derive(Debug, Clone)]
pub struct EditorDocument {
    pub material: Material,
    /// SHA-256 of the exact canonical `source.md` bytes. This is an optimistic token,
    /// not an atomic filesystem compare-and-swap against non-cooperating writers.
    pub source_token: String,
}
#[derive(Debug, Clone)]
pub struct EditorRecoveryDraft {
    pub material_id: Id,
    pub body: String,
    pub base_revision: u32,
    pub base_source_token: String,
    pub edit_sequence: u32,
    pub modified_at: DateTime<Utc>,
    /// Content and sidecar identity used to make deletion conditional.
    pub draft_token: String,
}
pub enum Capture {
    Text {
        metadata: Metadata,
        body: String,
    },
    Url {
        metadata: Metadata,
        url: String,
        body: String,
    },
    /// Trusted native/CLI file selection, never deserialized from web DTO.
    File {
        metadata: Metadata,
        path: PathBuf,
    },
}
pub enum Change {
    Metadata(Metadata),
    Confirm {
        memory: Memory,
        actions: Vec<DerivedAction>,
    },
    Analysis(Analysis),
    Policy(Policy),
    Delete(DateTime<Utc>),
}
pub trait MaterialRepository: Send + Sync {
    fn capture(&self, input: Capture) -> Result<Material>;
    fn get(&self, id: Id) -> Result<Material>;
    fn editor_document(&self, id: Id) -> Result<EditorDocument>;
    fn edit_body(
        &self,
        id: Id,
        expected_revision: u32,
        expected_source_token: &str,
        body: String,
    ) -> Result<EditorDocument>;
    fn save_editor_recovery_draft(
        &self,
        id: Id,
        base_revision: u32,
        base_source_token: &str,
        edit_sequence: u32,
        body: String,
    ) -> Result<EditorRecoveryDraft>;
    fn editor_recovery_draft(&self, id: Id) -> Result<Option<EditorRecoveryDraft>>;
    fn delete_editor_recovery_draft(
        &self,
        id: Id,
        expected_edit_sequence: u32,
        expected_draft_token: &str,
    ) -> Result<bool>;
    fn list(&self, offset: u32, limit: u32, memory_only: bool) -> Result<Vec<Material>>;
    fn inbox(&self, offset: u32, limit: u32) -> Result<Vec<Material>>;
    fn search(&self, query: &str, limit: u32) -> Result<Vec<Material>>;
    fn change(&self, id: Id, expected: u32, change: Change) -> Result<Material>;
    fn read_original(&self, id: Id) -> Result<Vec<u8>>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisLocation {
    Local,
    Cloud,
}
pub trait AnalysisProvider: Send + Sync {
    fn location(&self) -> AnalysisLocation;
    /// Honest provider label shown to the user (must not claim model quality).
    fn label(&self) -> &'static str {
        match self.location() {
            AnalysisLocation::Local => "local: unknown provider",
            AnalysisLocation::Cloud => "cloud: unknown provider",
        }
    }
    /// Whether this provider should run automatically right after capture.
    /// Default `false`: analysis is only on explicit request. Deterministic local rules
    /// opt in so suggestions appear without a manual step.
    fn analyzes_on_capture(&self) -> bool {
        false
    }
    fn analyze(&self, material: &Material) -> Result<Analysis>;
}
pub struct SyncReceipt {
    pub etag: String,
}
/// Implementations must check consent; runtime currently has no network adapter.
pub trait SyncProvider: Send + Sync {
    fn sync(&self, material: &Material) -> Result<SyncReceipt>;
}
