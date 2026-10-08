use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use vemi_app::{App, NoSync, NoopAnalysis, RulesAnalysis};
use vemi_core::{
    clock::SystemClock,
    error::{DomainError, Result},
    id::Id,
    model::{ActionDraft, ActionKind, Analysis, Material, Metadata, Policy},
    ports::{AnalysisLocation, AnalysisProvider, Capture, SyncProvider},
};
use vemi_storage::Vault;
fn setup(provider: Arc<dyn AnalysisProvider>) -> (tempfile::TempDir, App) {
    let d = tempfile::tempdir().unwrap();
    let app = App::new(
        Arc::new(Vault::open(d.path()).unwrap()),
        provider,
        Arc::new(SystemClock),
    );
    (d, app)
}
fn capture(app: &App) -> Material {
    app.capture(Capture::Text {
        metadata: Metadata {
            title: "User title".into(),
            ..Default::default()
        },
        body: "source".into(),
    })
    .unwrap()
}
struct Counting {
    calls: AtomicUsize,
    location: AnalysisLocation,
}
impl AnalysisProvider for Counting {
    fn location(&self) -> AnalysisLocation {
        self.location
    }
    fn analyze(&self, _: &Material) -> Result<Analysis> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Analysis {
            provider: "test only".into(),
            summary: "suggested".into(),
            ..Default::default()
        })
    }
}
#[test]
fn reanalysis_preserves_user_confirmed_memory_and_actions() {
    let p = Arc::new(Counting {
        calls: AtomicUsize::new(0),
        location: AnalysisLocation::Local,
    });
    let (_dir, app) = setup(p.clone());
    let m = capture(&app);
    let metadata = Metadata {
        title: "Corrected by user".into(),
        ..Default::default()
    };
    let confirmed = app
        .confirm(
            m.id,
            1,
            "user memory".into(),
            metadata.clone(),
            vec![ActionDraft::new(ActionKind::Task, "Check report")],
        )
        .unwrap();
    let result = app.reanalyze(m.id, confirmed.revision).unwrap();
    assert_eq!(result.confirmed, confirmed.confirmed);
    assert_eq!(result.metadata, metadata);
    assert_eq!(result.actions, confirmed.actions);
    assert_eq!(p.calls.load(Ordering::SeqCst), 1);
}
#[test]
fn local_only_blocks_cloud_provider_before_call() {
    let p = Arc::new(Counting {
        calls: AtomicUsize::new(0),
        location: AnalysisLocation::Cloud,
    });
    let (_dir, app) = setup(p.clone());
    let m = capture(&app);
    assert!(matches!(
        app.reanalyze(m.id, 1),
        Err(DomainError::PermissionDenied)
    ));
    assert_eq!(p.calls.load(Ordering::SeqCst), 0);
}
#[test]
fn sync_permission_does_not_allow_cloud_ai() {
    let (_dir, app) = setup(Arc::new(NoopAnalysis));
    let m = capture(&app);
    let m = app
        .set_policy(
            m.id,
            1,
            Policy {
                sync_allowed: true,
                cloud_ai_allowed: false,
            },
        )
        .unwrap();
    assert!(matches!(
        app.request_cloud_ai(m.id, m.revision),
        Err(DomainError::PermissionDenied)
    ));
    assert!(matches!(NoSync.sync(&m), Err(DomainError::NotSupported)));
}
#[test]
fn cloud_ai_opt_in_has_no_network_implementation() {
    let (_dir, app) = setup(Arc::new(NoopAnalysis));
    let m = capture(&app);
    let m = app
        .set_policy(
            m.id,
            1,
            Policy {
                sync_allowed: false,
                cloud_ai_allowed: true,
            },
        )
        .unwrap();
    assert!(matches!(
        app.request_cloud_ai(m.id, m.revision),
        Err(DomainError::NotSupported)
    ));
    assert!(matches!(
        NoSync.sync(&m),
        Err(DomainError::PermissionDenied)
    ));
}
#[test]
fn noop_is_honest_and_empty() {
    let (_dir, app) = setup(Arc::new(NoopAnalysis));
    let m = capture(&app);
    let m = app.reanalyze(m.id, 1).unwrap();
    assert!(m.analysis.summary.is_empty());
    assert_eq!(m.analysis.provider, "noop: no model");
    assert!(m.analysis.suggested_actions.is_empty());
}
#[test]
fn stale_revision_does_not_start_analysis() {
    let p = Arc::new(Counting {
        calls: AtomicUsize::new(0),
        location: AnalysisLocation::Local,
    });
    let (_dir, app) = setup(p.clone());
    let m = capture(&app);
    app.update(
        m.id,
        1,
        Metadata {
            title: "Changed".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(matches!(app.reanalyze(m.id, 1), Err(DomainError::Conflict)));
    assert_eq!(p.calls.load(Ordering::SeqCst), 0);
}
#[test]
fn invalid_confirm_leaves_snapshot_unchanged() {
    let (_dir, app) = setup(Arc::new(NoopAnalysis));
    let m = capture(&app);
    assert!(
        app.confirm(
            m.id,
            1,
            "valid".into(),
            m.metadata.clone(),
            vec![ActionDraft::new(ActionKind::Task, "")]
        )
        .is_err()
    );
    assert_eq!(app.get(m.id).unwrap(), m);
}
#[test]
fn deleted_material_cannot_trigger_analysis() {
    let p = Arc::new(Counting {
        calls: AtomicUsize::new(0),
        location: AnalysisLocation::Local,
    });
    let (_dir, app) = setup(p.clone());
    let m = capture(&app);
    app.delete(m.id, 1).unwrap();
    assert!(app.reanalyze(m.id, 2).is_err());
    assert_eq!(p.calls.load(Ordering::SeqCst), 0);
}
#[test]
fn unknown_id_is_not_found() {
    let (_dir, app) = setup(Arc::new(NoopAnalysis));
    assert!(matches!(app.get(Id::new()), Err(DomainError::NotFound)));
}
#[test]
fn reconfirm_preserves_unchanged_action_ids() {
    let (_dir, app) = setup(Arc::new(NoopAnalysis));
    let m = capture(&app);
    let m = app
        .confirm(
            m.id,
            1,
            "memory".into(),
            m.metadata.clone(),
            vec![ActionDraft::new(ActionKind::Task, "Review")],
        )
        .unwrap();
    let confirmed = app
        .confirm(
            m.id,
            m.revision,
            "edited memory".into(),
            m.metadata.clone(),
            vec![ActionDraft::new(ActionKind::Task, "Review")],
        )
        .unwrap();
    assert_eq!(confirmed.actions[0].id, m.actions[0].id);
}
#[test]
fn confirmed_suggested_task_becomes_a_persisted_action() {
    let d = tempfile::tempdir().unwrap();
    let clock: Arc<dyn vemi_core::ports::Clock> = Arc::new(SystemClock);
    let app = App::new(
        Arc::new(Vault::open(d.path()).unwrap()),
        Arc::new(RulesAnalysis::new(clock.clone())),
        clock,
    );
    let material = app
        .capture(Capture::Text {
            metadata: Metadata {
                title: "Call home".into(),
                ..Default::default()
            },
            body: "Позвонить маме завтра".into(),
        })
        .unwrap();
    let suggestion = material
        .analysis
        .suggested_actions
        .first()
        .expect("local task suggestion");
    assert_eq!(suggestion.kind, ActionKind::Task);
    let confirmed = app
        .confirm(
            material.id,
            material.revision,
            material.body.clone(),
            material.metadata.clone(),
            vec![ActionDraft {
                kind: suggestion.kind,
                title: suggestion.title.clone(),
                id: None,
                due: suggestion.due,
                start: suggestion.start,
                end: suggestion.end,
                confidence: suggestion.confidence,
                evidence: suggestion.evidence.clone(),
            }],
        )
        .unwrap();
    assert_eq!(confirmed.actions.len(), 1);
    assert_eq!(confirmed.actions[0].kind, ActionKind::Task);
    assert_eq!(confirmed.actions[0].title, suggestion.title);
    assert_eq!(confirmed.actions[0].due, suggestion.due);
    assert_eq!(app.get(material.id).unwrap().actions, confirmed.actions);
}
