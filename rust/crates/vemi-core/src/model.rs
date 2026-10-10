//! Material-first domain. Files are authoritative; SQL is a derived index.
use crate::{
    error::{DomainError, Result},
    id::Id,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_TEXT: usize = 1024 * 1024;
pub const MAX_FILE: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    Text,
    Url,
    Pdf,
    Image,
    File,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfTextStatus {
    #[default]
    NotApplicable,
    Pending,
    Extracted,
    NoText,
    SkippedLarge,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Metadata {
    pub title: String,
    pub category: String,
    pub project: String,
    pub tags: Vec<String>,
}
impl Metadata {
    pub fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty()
            || self.title.chars().count() > 200
            || self.category.chars().count() > 100
            || self.project.chars().count() > 100
            || self.tags.len() > 32
            || self
                .tags
                .iter()
                .any(|t| t.trim().is_empty() || t.chars().count() > 64)
            || [&self.title, &self.category, &self.project]
                .iter()
                .any(|t| t.chars().any(char::is_control))
            || self.tags.iter().any(|t| t.chars().any(char::is_control))
        {
            return Err(DomainError::Invalid(
                "Неверные metadata: title 1–200, category/project до 100, tags до 32×64".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Policy {
    pub sync_allowed: bool,
    pub cloud_ai_allowed: bool,
}
impl Policy {
    pub fn is_local_only(self) -> bool {
        !self.sync_allowed && !self.cloud_ai_allowed
    }
    pub fn require_cloud_ai(self) -> Result<()> {
        if self.cloud_ai_allowed {
            Ok(())
        } else {
            Err(DomainError::PermissionDenied)
        }
    }
    pub fn require_sync(self) -> Result<()> {
        if self.sync_allowed {
            Ok(())
        } else {
            Err(DomainError::PermissionDenied)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Task,
    Event,
    Note,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Open,
    Done,
}
/// A derived action: a `Task`, `Event` or `Note` proposed from, or confirmed for, a Material.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DerivedAction {
    pub id: Id,
    pub material_id: Id,
    pub kind: ActionKind,
    pub title: String,
    /// Task lifecycle. Older Vaults omit this field and are read as open.
    #[serde(default, skip_serializing_if = "is_open")]
    pub status: TaskStatus,
    /// Task deadline (`None` for events/notes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<NaiveDate>,
    /// Event start (UTC); `None` when not determined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<DateTime<Utc>>,
    /// Event end (UTC); only when explicitly known — never invented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<DateTime<Utc>>,
    /// Extraction confidence as a percent `0..=100` (`0` = unknown or human input).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub confidence: u8,
    /// Source quote the action was extracted from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub evidence: String,
}

/// Action proposed for confirmation. Distinct from [`DerivedAction`]: no ids yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionDraft {
    pub kind: ActionKind,
    pub title: String,
    /// Existing action identity is carried through confirmation edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub confidence: u8,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub evidence: String,
}
impl ActionDraft {
    /// A drafts action with no dates (human input or a plain note).
    pub fn new(kind: ActionKind, title: impl Into<String>) -> Self {
        Self {
            kind,
            title: title.into(),
            id: None,
            due: None,
            start: None,
            end: None,
            confidence: 0,
            evidence: String::new(),
        }
    }
    /// Turn a proposed action into a stored one with `id`.
    pub fn into_action(self, id: Id, material_id: Id) -> DerivedAction {
        DerivedAction {
            id,
            material_id,
            kind: self.kind,
            title: self.title,
            status: TaskStatus::Open,
            due: self.due,
            start: self.start,
            end: self.end,
            confidence: self.confidence,
            evidence: self.evidence,
        }
    }
}
fn is_open(v: &TaskStatus) -> bool {
    *v == TaskStatus::Open
}
fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Analysis {
    pub provider: String,
    pub summary: String,
    pub suggested_metadata: Option<Metadata>,
    pub entities: Vec<String>,
    pub relations: Vec<String>,
    pub suggested_actions: Vec<DerivedAction>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Memory {
    pub text: String,
    pub metadata: Metadata,
    pub confirmed_at: DateTime<Utc>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    #[default]
    Local,
    Dirty,
    Synced,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Material {
    pub format_version: u32,
    pub id: Id,
    pub kind: MaterialKind,
    pub revision: u32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub metadata: Metadata,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub extracted_text: String,
    #[serde(default)]
    pub pdf_text_status: PdfTextStatus,
    pub url: Option<String>,
    pub original_ref: Option<String>,
    pub original_name: Option<String>,
    pub analysis: Analysis,
    pub confirmed: Option<Memory>,
    pub actions: Vec<DerivedAction>,
    pub policy: Policy,
    pub sync_state: SyncState,
    pub remote_etag: Option<String>,
}

/// Lightweight task-list projection; deliberately excludes the Material's source and analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskMaterialSummary {
    pub id: Id,
    pub revision: u32,
    pub title: String,
    pub project: String,
    pub tags: Vec<String>,
    pub tasks: Vec<DerivedAction>,
}

impl Material {
    pub fn new(kind: MaterialKind, metadata: Metadata, now: DateTime<Utc>) -> Self {
        Self {
            format_version: 1,
            id: Id::new(),
            kind,
            revision: 1,
            created_at: now,
            updated_at: now,
            deleted_at: None,
            metadata,
            body: String::new(),
            extracted_text: String::new(),
            pdf_text_status: if kind == MaterialKind::Pdf {
                PdfTextStatus::Pending
            } else {
                PdfTextStatus::NotApplicable
            },
            url: None,
            original_ref: None,
            original_name: None,
            analysis: Analysis::default(),
            confirmed: None,
            actions: vec![],
            policy: Policy::default(),
            sync_state: SyncState::Local,
            remote_etag: None,
        }
    }
    pub fn validate(&self) -> Result<()> {
        self.metadata.validate()?;
        if self.format_version != 1
            || self.revision == 0
            || self.body.len() > MAX_TEXT
            || self.body.contains('\0')
            || self.extracted_text.len() > MAX_TEXT
            || self.extracted_text.contains('\0')
            || (self.kind != MaterialKind::Pdf
                && (!self.extracted_text.is_empty()
                    || self.pdf_text_status != PdfTextStatus::NotApplicable))
            || (self.kind == MaterialKind::Pdf
                && self.pdf_text_status == PdfTextStatus::NotApplicable)
            || (self.kind == MaterialKind::Pdf
                && ((self.pdf_text_status == PdfTextStatus::Extracted
                    && self.extracted_text.trim().is_empty())
                    || (self.pdf_text_status != PdfTextStatus::Extracted
                        && !self.extracted_text.is_empty())))
            || self.updated_at < self.created_at
            || self.deleted_at.is_some_and(|d| d < self.created_at)
            || self.analysis.summary.len() > MAX_TEXT
            || self.analysis.provider.len() > 128
            || self.actions.len() > 100
            || self.analysis.suggested_actions.len() > 100
            || self.analysis.entities.len() > 100
            || self.analysis.relations.len() > 100
            || self
                .analysis
                .entities
                .iter()
                .chain(&self.analysis.relations)
                .any(|s| s.len() > 1000)
            || self.remote_etag.as_ref().is_some_and(|s| s.len() > 200)
        {
            return Err(DomainError::Invalid("Неверный Material snapshot".into()));
        }
        if let Some(m) = &self.analysis.suggested_metadata {
            m.validate()?;
        }
        if let Some(m) = &self.confirmed {
            m.metadata.validate()?;
            if m.text.len() > MAX_TEXT || m.text.contains('\0') {
                return Err(DomainError::Invalid("Память слишком велика".into()));
            }
        }
        let mut action_ids = HashSet::with_capacity(self.actions.len());
        for action in &self.actions {
            if !action_ids.insert(action.id) {
                return Err(DomainError::Invalid(
                    "Повторяющийся ID подтверждённого действия".into(),
                ));
            }
        }
        for action in self.actions.iter().chain(&self.analysis.suggested_actions) {
            if action.material_id != self.id
                || (action.status == TaskStatus::Done && action.kind != ActionKind::Task)
                || action.title.trim().is_empty()
                || action.title.len() > 800
                || action.title.chars().any(char::is_control)
                || action.confidence > 100
                || action.evidence.len() > 1000
                || action.evidence.contains('\0')
            {
                return Err(DomainError::Invalid("Неверное производное действие".into()));
            }
        }
        match self.kind {
            MaterialKind::Text if self.url.is_some() || self.original_ref.is_some() => {
                return Err(DomainError::Invalid(
                    "Text не содержит binary/URL source".into(),
                ));
            }
            MaterialKind::Url => {
                let url = self
                    .url
                    .as_deref()
                    .ok_or_else(|| DomainError::Invalid("Нужен URL".into()))?;
                if !valid_url(url) || self.original_ref.is_some() {
                    return Err(DomainError::Invalid(
                        "Нужен http/https URL без credentials".into(),
                    ));
                }
            }
            MaterialKind::Pdf | MaterialKind::Image | MaterialKind::File
                if self.original_ref.is_none() || self.url.is_some() =>
            {
                return Err(DomainError::Invalid("Нужен local original".into()));
            }
            _ => {}
        }
        if let Some(reference) = &self.original_ref {
            let prefix = format!("originals/{}/source.", self.id);
            if !reference.starts_with(&prefix)
                || reference[prefix.len()..].is_empty()
                || !reference[prefix.len()..]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric())
                || reference.len() > 100
            {
                return Err(DomainError::Invalid(
                    "Небезопасная ссылка на оригинал".into(),
                ));
            }
        }
        if self.original_name.as_ref().is_some_and(|n| {
            n.len() > 255 || n.chars().any(char::is_control) || n.contains(['/', '\\', ':'])
        }) {
            return Err(DomainError::Invalid("Небезопасное имя файла".into()));
        }
        Ok(())
    }
    pub fn bump(&mut self, now: DateTime<Utc>) -> Result<()> {
        self.revision = self.revision.checked_add(1).ok_or(DomainError::Conflict)?;
        self.updated_at = now.max(self.updated_at);
        self.sync_state = if self.policy.sync_allowed {
            SyncState::Dirty
        } else {
            SyncState::Local
        };
        Ok(())
    }
}
pub fn valid_url(url: &str) -> bool {
    url.len() <= 4096
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        && url::Url::parse(url).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_is_local_only() {
        assert!(Policy::default().is_local_only());
    }
    #[test]
    fn permissions_independent() {
        let p = Policy {
            sync_allowed: true,
            cloud_ai_allowed: false,
        };
        assert!(p.require_sync().is_ok());
        assert!(p.require_cloud_ai().is_err());
        let p = Policy {
            sync_allowed: false,
            cloud_ai_allowed: true,
        };
        assert!(p.require_sync().is_err());
        assert!(p.require_cloud_ai().is_ok());
    }
    #[test]
    fn traversal_ref_rejected() {
        let mut m = Material::new(
            MaterialKind::File,
            Metadata {
                title: "File".into(),
                ..Default::default()
            },
            Utc::now(),
        );
        m.original_ref = Some("../../secret".into());
        assert!(m.validate().is_err());
    }
    #[test]
    fn malformed_metadata_rejected() {
        assert!(
            Metadata {
                title: "\n".into(),
                ..Default::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            Metadata {
                title: "ok".into(),
                tags: vec!["a".repeat(65)],
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn urls_never_fetch_and_credentials_rejected() {
        assert!(valid_url("https://example.org/page"));
        assert!(!valid_url("file:///secret"));
        assert!(!valid_url("https://user:pass@example.org"));
    }
    #[test]
    fn revision_overflow_rejected() {
        let mut m = Material::new(
            MaterialKind::Text,
            Metadata {
                title: "x".into(),
                ..Default::default()
            },
            Utc::now(),
        );
        m.revision = u32::MAX;
        assert!(m.bump(Utc::now()).is_err());
    }

    fn action(id: Id, kind: ActionKind, title: &str) -> DerivedAction {
        DerivedAction {
            id,
            material_id: Id::new(),
            kind,
            title: title.into(),
            status: TaskStatus::Open,
            due: None,
            start: None,
            end: None,
            confidence: 0,
            evidence: String::new(),
        }
    }

    fn material_with_actions(mut actions: Vec<DerivedAction>) -> Material {
        let mut material = Material::new(
            MaterialKind::Text,
            Metadata {
                title: "Actions".into(),
                ..Default::default()
            },
            Utc::now(),
        );
        for action in &mut actions {
            action.material_id = material.id;
        }
        material.actions = actions;
        material
    }

    #[test]
    fn duplicate_confirmed_task_ids_are_rejected() {
        let action_id = Id::new();
        let material = material_with_actions(vec![
            action(action_id, ActionKind::Task, "First"),
            action(action_id, ActionKind::Task, "Second"),
        ]);
        assert!(material.validate().is_err());
    }

    #[test]
    fn duplicate_task_and_event_ids_are_rejected() {
        let action_id = Id::new();
        let material = material_with_actions(vec![
            action(action_id, ActionKind::Task, "Task"),
            action(action_id, ActionKind::Event, "Event"),
        ]);
        assert!(material.validate().is_err());
    }

    #[test]
    fn unique_confirmed_ids_are_valid_and_suggested_ids_are_independent() {
        let shared_id = Id::new();
        let mut material = material_with_actions(vec![
            action(shared_id, ActionKind::Task, "Task"),
            action(Id::new(), ActionKind::Event, "Event"),
        ]);
        let mut suggested = action(shared_id, ActionKind::Task, "Suggested task");
        suggested.material_id = material.id;
        material.analysis.suggested_actions = vec![suggested];
        assert!(material.validate().is_ok());
    }
}
