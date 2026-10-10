//! Material use-cases. No knowledge of SQLite, files, Tauri or HTTP.
use std::sync::Arc;
use vemi_core::{
    error::{DomainError, Result},
    id::Id,
    model::{ActionDraft, Analysis, Material, Memory, Metadata, Policy, TaskStatus},
    ports::{
        AnalysisLocation, AnalysisProvider, Capture, Change, Clock, MaterialRepository,
        SyncProvider, SyncReceipt,
    },
};

pub struct App {
    repo: Arc<dyn MaterialRepository>,
    analysis: Arc<dyn AnalysisProvider>,
    clock: Arc<dyn Clock>,
}
impl App {
    pub fn new(
        repo: Arc<dyn MaterialRepository>,
        analysis: Arc<dyn AnalysisProvider>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            repo,
            analysis,
            clock,
        }
    }
    pub fn capture(&self, input: Capture) -> Result<Material> {
        let material = self.repo.capture(input)?;
        self.apply_local_analysis(material)
    }
    /// Run the local provider right after capture so suggestions appear without a manual step.
    fn apply_local_analysis(&self, material: Material) -> Result<Material> {
        if !self.analysis.analyzes_on_capture() {
            return Ok(material);
        }
        let analysis = self.analysis.analyze(&material)?;
        if analysis.suggested_actions.is_empty() {
            return Ok(material);
        }
        self.repo
            .change(material.id, material.revision, Change::Analysis(analysis))
    }
    pub fn get(&self, id: Id) -> Result<Material> {
        self.repo.get(id)
    }
    pub fn list(&self, offset: u32, limit: u32, memory_only: bool) -> Result<Vec<Material>> {
        self.repo.list(offset, limit, memory_only)
    }
    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<Material>> {
        self.repo.search(query, limit)
    }
    pub fn inbox(&self, offset: u32, limit: u32) -> Result<Vec<Material>> {
        self.repo.inbox(offset, limit)
    }
    pub fn list_tasks(&self) -> Result<Vec<vemi_core::model::TaskMaterialSummary>> {
        self.repo.list_tasks()
    }
    pub fn create_task(&self, title: String, due: Option<chrono::NaiveDate>) -> Result<Material> {
        self.repo.create_task(title, due)
    }
    pub fn update_task(
        &self,
        material_id: Id,
        expected: u32,
        action_id: Id,
        status: Option<TaskStatus>,
        due: Option<Option<chrono::NaiveDate>>,
    ) -> Result<Material> {
        if status.is_none() && due.is_none() {
            return Err(DomainError::Invalid(
                "Нужно изменить статус или дату задачи".into(),
            ));
        }
        self.repo.change(
            material_id,
            expected,
            Change::TaskUpdate {
                action_id,
                status,
                due,
            },
        )
    }
    pub fn update(&self, id: Id, expected: u32, metadata: Metadata) -> Result<Material> {
        metadata.validate()?;
        self.repo.change(id, expected, Change::Metadata(metadata))
    }
    pub fn delete(&self, id: Id, expected: u32) -> Result<Material> {
        self.repo
            .change(id, expected, Change::Delete(self.clock.now()))
    }
    pub fn set_policy(&self, id: Id, expected: u32, policy: Policy) -> Result<Material> {
        self.repo.change(id, expected, Change::Policy(policy))
    }
    pub fn confirm(
        &self,
        id: Id,
        expected: u32,
        text: String,
        metadata: Metadata,
        actions: Vec<ActionDraft>,
    ) -> Result<Material> {
        metadata.validate()?;
        let previous = self.get(id)?;
        if previous.revision != expected {
            return Err(DomainError::Conflict);
        }
        if actions.len() > 100 {
            return Err(DomainError::Invalid("До 100 производных действий".into()));
        }
        let memory = Memory {
            text,
            metadata,
            confirmed_at: self.clock.now(),
        };
        let mut reused = std::collections::HashSet::new();
        let actions = actions
            .into_iter()
            .map(|draft| {
                let retained = previous
                    .actions
                    .iter()
                    .enumerate()
                    .find(|(index, a)| {
                        !reused.contains(index) && draft.id == Some(a.id) && a.kind == draft.kind
                    })
                    .or_else(|| {
                        previous.actions.iter().enumerate().find(|(index, a)| {
                            !reused.contains(index)
                                && draft.id.is_none()
                                && a.kind == draft.kind
                                && a.title == draft.title
                                && a.due == draft.due
                                && a.start == draft.start
                                && a.end == draft.end
                        })
                    });
                let action_id = if let Some((index, a)) = retained {
                    reused.insert(index);
                    a.id
                } else {
                    Id::new()
                };
                let mut action = draft.into_action(action_id, id);
                if let Some((_, prior)) = retained {
                    action.status = prior.status;
                }
                action
            })
            .collect();
        self.repo
            .change(id, expected, Change::Confirm { memory, actions })
    }
    pub fn reanalyze(&self, id: Id, expected: u32) -> Result<Material> {
        let m = self.get(id)?;
        if m.revision != expected {
            return Err(DomainError::Conflict);
        }
        if m.deleted_at.is_some() {
            return Err(DomainError::NotFound);
        }
        if self.analysis.location() == AnalysisLocation::Cloud {
            m.policy.require_cloud_ai()?;
        }
        let analysis = self.analysis.analyze(&m)?;
        self.repo.change(id, expected, Change::Analysis(analysis))
    }
    pub fn request_cloud_ai(&self, id: Id, expected: u32) -> Result<Material> {
        let m = self.get(id)?;
        if m.revision != expected {
            return Err(DomainError::Conflict);
        }
        if m.deleted_at.is_some() {
            return Err(DomainError::NotFound);
        }
        m.policy.require_cloud_ai()?;
        Err(DomainError::NotSupported)
    }
    /// Honest analysis provider label for the status screen.
    pub fn analysis_label(&self) -> &'static str {
        self.analysis.label()
    }
    pub fn read_original(&self, id: Id) -> Result<Vec<u8>> {
        self.repo.read_original(id)
    }
}
/// No model/no quality claims. Empty suggestions exercise the local processing boundary.
pub struct NoopAnalysis;
impl AnalysisProvider for NoopAnalysis {
    fn location(&self) -> AnalysisLocation {
        AnalysisLocation::Local
    }
    fn label(&self) -> &'static str {
        "noop: no model"
    }
    fn analyze(&self, _: &Material) -> Result<Analysis> {
        Ok(Analysis {
            provider: self.label().into(),
            ..Default::default()
        })
    }
}
/// Local deterministic rules provider: no network, no model. Proposes actions only.
pub struct RulesAnalysis {
    clock: Arc<dyn Clock>,
}
impl RulesAnalysis {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}
impl AnalysisProvider for RulesAnalysis {
    fn location(&self) -> AnalysisLocation {
        AnalysisLocation::Local
    }
    fn label(&self) -> &'static str {
        vemi_core::rules::PROVIDER
    }
    fn analyzes_on_capture(&self) -> bool {
        true
    }
    fn analyze(&self, material: &Material) -> Result<Analysis> {
        Ok(vemi_core::rules::analyze(
            &material.body,
            self.clock.now(),
            material.id,
        ))
    }
}
pub struct NoSync;
impl SyncProvider for NoSync {
    fn sync(&self, m: &Material) -> Result<SyncReceipt> {
        m.policy.require_sync()?;
        Err(DomainError::NotSupported)
    }
}
