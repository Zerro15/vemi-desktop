//! Wire DTOs only: no domain UUID/chrono/storage/native paths leak into UI.
use serde::{Deserialize, Serialize};
use specta::Type;
use vemi_core::model;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKindDto {
    Text,
    Url,
    Pdf,
    Image,
    File,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ActionKindDto {
    Task,
    Event,
    Note,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatusDto {
    Open,
    Done,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MetadataDto {
    pub title: String,
    pub category: String,
    pub project: String,
    pub tags: Vec<String>,
}
impl From<MetadataDto> for model::Metadata {
    fn from(v: MetadataDto) -> Self {
        Self {
            title: v.title,
            category: v.category,
            project: v.project,
            tags: v.tags,
        }
    }
}
impl From<model::Metadata> for MetadataDto {
    fn from(v: model::Metadata) -> Self {
        Self {
            title: v.title,
            category: v.category,
            project: v.project,
            tags: v.tags,
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PolicyDto {
    pub sync_allowed: bool,
    pub cloud_ai_allowed: bool,
}
impl From<PolicyDto> for model::Policy {
    fn from(v: PolicyDto) -> Self {
        Self {
            sync_allowed: v.sync_allowed,
            cloud_ai_allowed: v.cloud_ai_allowed,
        }
    }
}
impl From<model::Policy> for PolicyDto {
    fn from(v: model::Policy) -> Self {
        Self {
            sync_allowed: v.sync_allowed,
            cloud_ai_allowed: v.cloud_ai_allowed,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionInput {
    #[serde(default)]
    pub id: Option<String>,
    pub kind: ActionKindDto,
    pub title: String,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default)]
    pub confidence: u8,
    #[serde(default)]
    pub evidence: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActionDto {
    pub id: String,
    pub material_id: String,
    pub kind: ActionKindDto,
    pub status: TaskStatusDto,
    pub title: String,
    pub due: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub confidence: u8,
    pub evidence: String,
}
impl From<model::DerivedAction> for ActionDto {
    fn from(v: model::DerivedAction) -> Self {
        Self {
            id: v.id.to_string(),
            material_id: v.material_id.to_string(),
            kind: action_kind(v.kind),
            status: match v.status {
                model::TaskStatus::Open => TaskStatusDto::Open,
                model::TaskStatus::Done => TaskStatusDto::Done,
            },
            title: v.title,
            due: v.due.map(|d| d.to_string()),
            start: v.start.map(|t| t.to_rfc3339()),
            end: v.end.map(|t| t.to_rfc3339()),
            confidence: v.confidence,
            evidence: v.evidence,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskSourceDto {
    pub material_id: String,
    pub title: String,
    pub project: String,
    pub tags: Vec<String>,
    pub revision: u32,
}
impl TaskSourceDto {
    pub fn from_material(material: &model::Material) -> Self {
        Self {
            material_id: material.id.to_string(),
            title: material.metadata.title.clone(),
            project: material.metadata.project.clone(),
            tags: material.metadata.tags.clone(),
            revision: material.revision,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskItemDto {
    pub action: ActionDto,
    pub source: TaskSourceDto,
}
impl TaskItemDto {
    pub fn from_source(source: TaskSourceDto, action: model::DerivedAction) -> Self {
        Self {
            action: action.into(),
            source,
        }
    }
}
pub fn action_kind(v: model::ActionKind) -> ActionKindDto {
    match v {
        model::ActionKind::Task => ActionKindDto::Task,
        model::ActionKind::Event => ActionKindDto::Event,
        model::ActionKind::Note => ActionKindDto::Note,
    }
}
impl From<ActionKindDto> for model::ActionKind {
    fn from(v: ActionKindDto) -> Self {
        match v {
            ActionKindDto::Task => Self::Task,
            ActionKindDto::Event => Self::Event,
            ActionKindDto::Note => Self::Note,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisDto {
    pub provider: String,
    pub summary: String,
    pub suggested_metadata: Option<MetadataDto>,
    pub entities: Vec<String>,
    pub relations: Vec<String>,
    pub suggested_actions: Vec<ActionDto>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryDto {
    pub text: String,
    pub metadata: MetadataDto,
    pub confirmed_at: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SyncStateDto {
    Local,
    Dirty,
    Synced,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PdfTextStatusDto {
    NotApplicable,
    Pending,
    Extracted,
    NoText,
    SkippedLarge,
    Failed,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MaterialDto {
    pub id: String,
    pub kind: MaterialKindDto,
    pub revision: u32,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
    pub metadata: MetadataDto,
    pub body: String,
    pub pdf_text_status: PdfTextStatusDto,
    pub url: Option<String>,
    pub original_ref: Option<String>,
    pub original_name: Option<String>,
    pub analysis: AnalysisDto,
    pub confirmed: Option<MemoryDto>,
    pub actions: Vec<ActionDto>,
    pub policy: PolicyDto,
    pub sync_state: SyncStateDto,
    pub remote_etag: Option<String>,
}
impl From<model::Material> for MaterialDto {
    fn from(v: model::Material) -> Self {
        Self {
            id: v.id.to_string(),
            kind: match v.kind {
                model::MaterialKind::Text => MaterialKindDto::Text,
                model::MaterialKind::Url => MaterialKindDto::Url,
                model::MaterialKind::Pdf => MaterialKindDto::Pdf,
                model::MaterialKind::Image => MaterialKindDto::Image,
                model::MaterialKind::File => MaterialKindDto::File,
            },
            revision: v.revision,
            created_at: v.created_at.to_rfc3339(),
            updated_at: v.updated_at.to_rfc3339(),
            deleted_at: v.deleted_at.map(|t| t.to_rfc3339()),
            metadata: v.metadata.into(),
            body: v.body,
            pdf_text_status: match v.pdf_text_status {
                model::PdfTextStatus::NotApplicable => PdfTextStatusDto::NotApplicable,
                model::PdfTextStatus::Pending => PdfTextStatusDto::Pending,
                model::PdfTextStatus::Extracted => PdfTextStatusDto::Extracted,
                model::PdfTextStatus::NoText => PdfTextStatusDto::NoText,
                model::PdfTextStatus::SkippedLarge => PdfTextStatusDto::SkippedLarge,
                model::PdfTextStatus::Failed => PdfTextStatusDto::Failed,
            },
            url: v.url,
            original_ref: v.original_ref,
            original_name: v.original_name,
            analysis: AnalysisDto {
                provider: v.analysis.provider,
                summary: v.analysis.summary,
                suggested_metadata: v.analysis.suggested_metadata.map(Into::into),
                entities: v.analysis.entities,
                relations: v.analysis.relations,
                suggested_actions: v
                    .analysis
                    .suggested_actions
                    .into_iter()
                    .map(Into::into)
                    .collect(),
            },
            confirmed: v.confirmed.map(|m| MemoryDto {
                text: m.text,
                metadata: m.metadata.into(),
                confirmed_at: m.confirmed_at.to_rfc3339(),
            }),
            actions: v.actions.into_iter().map(Into::into).collect(),
            policy: v.policy.into(),
            sync_state: match v.sync_state {
                model::SyncState::Local => SyncStateDto::Local,
                model::SyncState::Dirty => SyncStateDto::Dirty,
                model::SyncState::Synced => SyncStateDto::Synced,
            },
            remote_etag: v.remote_etag,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureTextRequest {
    pub metadata: MetadataDto,
    pub body: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureUrlRequest {
    pub metadata: MetadataDto,
    pub url: String,
    pub body: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureFileRequest {
    pub metadata: MetadataDto,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IdRequest {
    pub id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MutationRequest {
    pub id: String,
    pub expected_revision: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateRequest {
    pub id: String,
    pub expected_revision: u32,
    pub metadata: MetadataDto,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfirmRequest {
    pub id: String,
    pub expected_revision: u32,
    pub text: String,
    pub metadata: MetadataDto,
    pub actions: Vec<ActionInput>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PolicyRequest {
    pub id: String,
    pub expected_revision: u32,
    pub policy: PolicyDto,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListRequest {
    pub offset: u32,
    pub limit: u32,
    pub memory_only: bool,
    #[serde(default)]
    pub inbox_only: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchRequest {
    pub query: String,
    pub limit: u32,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AiTarget {
    Local,
    Cloud,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiRequest {
    pub id: String,
    pub expected_revision: u32,
    pub target: AiTarget,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskMutationRequest {
    pub material_id: String,
    pub action_id: String,
    pub expected_revision: u32,
    #[serde(default)]
    pub status: Option<TaskStatusDto>,
    /// Omitted = unchanged, empty string = clear due, date = set due.
    #[serde(default)]
    pub due: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateTaskRequest {
    pub title: String,
    #[serde(default)]
    pub due: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(
    tag = "command",
    content = "payload",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum CommandRequest {
    CaptureText(CaptureTextRequest),
    CaptureUrl(CaptureUrlRequest),
    CaptureFile(CaptureFileRequest),
    GetMaterial(IdRequest),
    ListMaterials(ListRequest),
    UpdateMaterial(UpdateRequest),
    DeleteMaterial(MutationRequest),
    ConfirmMaterial(ConfirmRequest),
    ReanalyzeMaterial(MutationRequest),
    SearchMaterials(SearchRequest),
    GetStoragePolicy(IdRequest),
    SetStoragePolicy(PolicyRequest),
    RequestAiProcessing(AiRequest),
    InspectOriginal(IdRequest),
    ListTasks,
    MutateTask(TaskMutationRequest),
    CreateTask(CreateTaskRequest),
    Status,
}
impl CommandRequest {
    pub fn changes_material(&self) -> bool {
        matches!(
            self,
            Self::CaptureText(_)
                | Self::CaptureUrl(_)
                | Self::CaptureFile(_)
                | Self::UpdateMaterial(_)
                | Self::DeleteMaterial(_)
                | Self::ConfirmMaterial(_)
                | Self::ReanalyzeMaterial(_)
                | Self::SetStoragePolicy(_)
                | Self::RequestAiProcessing(_)
                | Self::MutateTask(_)
                | Self::CreateTask(_)
        )
    }
}

#[cfg(test)]
mod task_event_tests {
    use super::*;

    #[test]
    fn task_commands_are_material_changes() {
        assert!(
            CommandRequest::CreateTask(CreateTaskRequest {
                title: "Task".into(),
                due: None,
            })
            .changes_material()
        );
        assert!(
            CommandRequest::MutateTask(TaskMutationRequest {
                material_id: "material".into(),
                action_id: "action".into(),
                expected_revision: 1,
                status: None,
                due: Some("2026-10-10".into()),
            })
            .changes_material()
        );
        assert!(!CommandRequest::ListTasks.changes_material());
    }

    #[test]
    fn many_tasks_copy_only_lightweight_source_fields() {
        let mut material = model::Material::new(
            model::MaterialKind::Text,
            model::Metadata {
                title: "Источник".into(),
                project: "Проект".into(),
                tags: vec!["важно".into()],
                ..Default::default()
            },
            chrono::Utc::now(),
        );
        material.body = "x".repeat(900_000);
        material.confirmed = Some(model::Memory {
            text: "Суть".into(),
            metadata: material.metadata.clone(),
            confirmed_at: chrono::Utc::now(),
        });
        material.actions = (0..100)
            .map(|index| model::DerivedAction {
                id: vemi_core::id::Id::new(),
                material_id: material.id,
                kind: model::ActionKind::Task,
                title: format!("Задача {index}"),
                status: model::TaskStatus::Open,
                due: None,
                start: None,
                end: None,
                confidence: 0,
                evidence: String::new(),
            })
            .collect();
        material.validate().unwrap();
        let tasks = crate::task_items_from_materials(vec![material]);
        assert_eq!(tasks.len(), 100);
        assert!(tasks.iter().all(|task| task.source.title == "Источник"
            && task.source.project == "Проект"
            && task.source.tags.len() == 1
            && task.source.tags[0] == "важно"));
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MaterialPage {
    pub items: Vec<MaterialDto>,
    pub next_offset: Option<u32>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PolicySnapshot {
    pub id: String,
    pub revision: u32,
    pub policy: PolicyDto,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StatusDto {
    pub contract_version: u32,
    pub offline: bool,
    pub sync_supported: bool,
    pub cloud_ai_supported: bool,
    pub local_ai_provider: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OriginalInfo {
    pub name: String,
    pub size_bytes: u32,
    pub preview: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum CommandResponse {
    Material(Box<MaterialDto>),
    Materials(MaterialPage),
    Policy(PolicySnapshot),
    Status(StatusDto),
    Original(OriginalInfo),
    Tasks(Vec<TaskItemDto>),
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MaterialChanged {
    pub id: String,
    pub revision: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgress {
    pub state: String,
    pub supported: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StorageCommand {
    Check,
    Backup,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageFinding {
    pub severity: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageResult {
    pub healthy: bool,
    pub materials: u32,
    pub findings: Vec<StorageFinding>,
    pub backup_name: Option<String>,
    pub files: Option<u32>,
}
