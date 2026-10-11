//! Rust DTO → TypeScript boundary and command dispatcher; no Tauri dependency.
mod dto;
mod error;
pub mod nearby;
use chrono::{DateTime, NaiveDate, Utc};
pub use dto::*;
pub use error::*;
use std::path::PathBuf;
use vemi_app::App;
use vemi_core::{
    error::DomainError,
    id::Id,
    model::ActionDraft,
    ports::{Capture, EditorDocument, EditorRecoveryDraft},
};
fn id(value: &str) -> Result<Id, CommandError> {
    value
        .parse()
        .map_err(|_| DomainError::Invalid("Неверный Material id".into()).into())
}
fn revision(value: u32) -> Result<u32, CommandError> {
    if value == 0 {
        Err(DomainError::Invalid("Revision должна быть положительной".into()).into())
    } else {
        Ok(value)
    }
}
fn source_token(value: &str) -> Result<(), CommandError> {
    if value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err(DomainError::Invalid("Неверный source token".into()).into())
    }
}
fn editor_document(document: EditorDocument) -> EditorDocumentDto {
    EditorDocumentDto {
        material: Box::new(document.material.into()),
        source_token: document.source_token,
        source_document_format: 1,
    }
}
fn editor_recovery_draft(draft: EditorRecoveryDraft) -> EditorRecoveryDraftDto {
    EditorRecoveryDraftDto {
        material_id: draft.material_id.to_string(),
        body: draft.body,
        base_revision: draft.base_revision,
        base_source_token: draft.base_source_token,
        edit_sequence: draft.edit_sequence,
        modified_at: draft
            .modified_at
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        draft_token: draft.draft_token,
    }
}
fn parse_date(value: &str) -> Result<NaiveDate, CommandError> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| DomainError::Invalid("Неверная дата действия".into()).into())
}
fn parse_instant(value: &str) -> Result<DateTime<Utc>, CommandError> {
    DateTime::parse_from_rfc3339(value)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| DomainError::Invalid("Неверное время действия".into()).into())
}
pub fn dispatch(
    app: &App,
    request: CommandRequest,
    selected_file: Option<PathBuf>,
) -> Result<CommandResponse, CommandError> {
    let material = match request {
        CommandRequest::CaptureText(r) => app.capture(Capture::Text {
            metadata: r.metadata.into(),
            body: r.body,
        })?,
        CommandRequest::CaptureUrl(r) => app.capture(Capture::Url {
            metadata: r.metadata.into(),
            url: r.url,
            body: r.body,
        })?,
        CommandRequest::CaptureFile(r) => {
            let path = selected_file.ok_or_else(|| CommandError {
                code: ErrorCode::Cancelled,
                message: "Выбор файла отменён".into(),
            })?;
            app.capture(Capture::File {
                metadata: r.metadata.into(),
                path,
            })?
        }
        CommandRequest::GetMaterial(r) => app.get(id(&r.id)?)?,
        CommandRequest::OpenEditorDocument(r) => {
            return Ok(CommandResponse::EditorDocument(editor_document(
                app.editor_document(id(&r.id)?)?,
            )));
        }
        CommandRequest::SaveEditorDocument(r) => {
            source_token(&r.expected_source_token)?;
            let document = app.edit_body(
                id(&r.id)?,
                revision(r.expected_revision)?,
                &r.expected_source_token,
                r.body,
            )?;
            return Ok(CommandResponse::EditorDocumentSaved(
                EditorDocumentSavedDto {
                    id: document.material.id.to_string(),
                    revision: document.material.revision,
                    source_token: document.source_token,
                    edit_sequence: r.edit_sequence,
                    source_document_format: 1,
                },
            ));
        }
        CommandRequest::GetEditorRecoveryDraft(r) => {
            let draft = app
                .editor_recovery_draft(id(&r.id)?)?
                .map(editor_recovery_draft);
            return Ok(CommandResponse::EditorRecoveryDraft(draft));
        }
        CommandRequest::SaveEditorRecoveryDraft(r) => {
            source_token(&r.base_source_token)?;
            if r.edit_sequence == 0 {
                return Err(
                    DomainError::Invalid("Edit sequence должна быть положительной".into()).into(),
                );
            }
            let draft = app.save_editor_recovery_draft(
                id(&r.id)?,
                revision(r.base_revision)?,
                &r.base_source_token,
                r.edit_sequence,
                r.body,
            )?;
            return Ok(CommandResponse::EditorRecoveryDraftSaved(
                editor_recovery_draft(draft),
            ));
        }
        CommandRequest::DeleteEditorRecoveryDraft(r) => {
            source_token(&r.draft_token)?;
            if r.edit_sequence == 0 {
                return Err(
                    DomainError::Invalid("Edit sequence должна быть положительной".into()).into(),
                );
            }
            let deleted =
                app.delete_editor_recovery_draft(id(&r.id)?, r.edit_sequence, &r.draft_token)?;
            return Ok(CommandResponse::EditorRecoveryDraftDeleted(
                EditorRecoveryDraftDeletedDto { deleted },
            ));
        }
        CommandRequest::ListMaterials(r) => {
            // Fetch one page; a full page has a possible next offset (empty next page ends traversal).
            let items = if r.inbox_only {
                app.inbox(r.offset, r.limit)?
            } else {
                app.list(r.offset, r.limit, r.memory_only)?
            };
            let next_offset = if items.len() == r.limit as usize {
                r.offset.checked_add(r.limit)
            } else {
                None
            };
            return Ok(CommandResponse::Materials(MaterialPage {
                items: items.into_iter().map(Into::into).collect(),
                next_offset,
            }));
        }
        CommandRequest::SearchMaterials(r) => {
            return Ok(CommandResponse::Materials(MaterialPage {
                items: app
                    .search(&r.query, r.limit)?
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                next_offset: None,
            }));
        }
        CommandRequest::UpdateMaterial(r) => app.update(
            id(&r.id)?,
            revision(r.expected_revision)?,
            r.metadata.into(),
        )?,
        CommandRequest::DeleteMaterial(r) => {
            app.delete(id(&r.id)?, revision(r.expected_revision)?)?
        }
        CommandRequest::ConfirmMaterial(r) => {
            let material_id = id(&r.id)?;
            let actions = r
                .actions
                .into_iter()
                .map(|a| {
                    Ok(ActionDraft {
                        kind: a.kind.into(),
                        title: a.title,
                        due: a.due.map(|s| parse_date(&s)).transpose()?,
                        start: a.start.map(|s| parse_instant(&s)).transpose()?,
                        end: a.end.map(|s| parse_instant(&s)).transpose()?,
                        confidence: a.confidence,
                        evidence: a.evidence,
                    })
                })
                .collect::<Result<Vec<_>, CommandError>>()?;
            app.confirm(
                material_id,
                revision(r.expected_revision)?,
                r.text,
                r.metadata.into(),
                actions,
            )?
        }
        CommandRequest::ReanalyzeMaterial(r) => {
            app.reanalyze(id(&r.id)?, revision(r.expected_revision)?)?
        }
        CommandRequest::GetStoragePolicy(r) => {
            let m = app.get(id(&r.id)?)?;
            return Ok(CommandResponse::Policy(PolicySnapshot {
                id: m.id.to_string(),
                revision: m.revision,
                policy: m.policy.into(),
            }));
        }
        CommandRequest::SetStoragePolicy(r) => {
            app.set_policy(id(&r.id)?, revision(r.expected_revision)?, r.policy.into())?
        }
        CommandRequest::RequestAiProcessing(r) => match r.target {
            AiTarget::Local => app.reanalyze(id(&r.id)?, revision(r.expected_revision)?)?,
            AiTarget::Cloud => app.request_cloud_ai(id(&r.id)?, revision(r.expected_revision)?)?,
        },
        CommandRequest::InspectOriginal(r) => {
            let id = id(&r.id)?;
            let m = app.get(id)?;
            if m.deleted_at.is_some() {
                return Err(DomainError::NotFound.into());
            }
            let bytes = app.read_original(id)?;
            let preview = m
                .original_ref
                .as_deref()
                .filter(|p| {
                    p.ends_with(".txt")
                        || p.ends_with(".md")
                        || p.ends_with(".csv")
                        || p.ends_with(".json")
                })
                .map(|_| String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).into_owned());
            return Ok(CommandResponse::Original(OriginalInfo {
                name: m.original_name.unwrap_or_else(|| "file".into()),
                size_bytes: bytes.len() as u32,
                preview,
            }));
        }
        CommandRequest::Status => {
            return Ok(CommandResponse::Status(StatusDto {
                contract_version: 1,
                offline: true,
                sync_supported: false,
                cloud_ai_supported: false,
                local_ai_provider: app.analysis_label().into(),
            }));
        }
    };
    Ok(CommandResponse::Material(Box::new(material.into())))
}
