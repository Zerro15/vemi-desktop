//! Rust DTO → TypeScript boundary and command dispatcher; no Tauri dependency.
mod dto;
mod error;
use chrono::{DateTime, NaiveDate, Utc};
pub use dto::*;
pub use error::*;
use std::path::PathBuf;
use vemi_app::App;
use vemi_core::{
    error::DomainError,
    id::Id,
    model::{ActionDraft, Material, TaskStatus},
    ports::Capture,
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
fn parse_date(value: &str) -> Result<NaiveDate, CommandError> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| DomainError::Invalid("Неверная дата действия".into()).into())
}
fn parse_instant(value: &str) -> Result<DateTime<Utc>, CommandError> {
    DateTime::parse_from_rfc3339(value)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| DomainError::Invalid("Неверное время действия".into()).into())
}
fn task_items_from_materials(materials: Vec<Material>) -> Vec<TaskItemDto> {
    materials
        .into_iter()
        .flat_map(|material| {
            let source = TaskSourceDto::from_material(&material);
            material
                .actions
                .into_iter()
                .filter(|action| action.kind == vemi_core::model::ActionKind::Task)
                .map(move |action| TaskItemDto::from_source(source.clone(), action))
        })
        .collect()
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
        CommandRequest::ListTasks => {
            let tasks = task_items_from_materials(app.list_tasks()?);
            return Ok(CommandResponse::Tasks(tasks));
        }
        CommandRequest::MutateTask(r) => {
            let status = r.status.map(|status| match status {
                TaskStatusDto::Open => TaskStatus::Open,
                TaskStatusDto::Done => TaskStatus::Done,
            });
            let due = r
                .due
                .map(|value| {
                    if value.is_empty() {
                        Ok(None)
                    } else {
                        parse_date(&value).map(Some)
                    }
                })
                .transpose()?;
            app.update_task(
                id(&r.material_id)?,
                revision(r.expected_revision)?,
                id(&r.action_id)?,
                status,
                due,
            )?
        }
        CommandRequest::CreateTask(r) => {
            let due = r.due.map(|value| parse_date(&value)).transpose()?;
            app.create_task(r.title, due)?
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
                        id: a.id.as_deref().map(id).transpose()?,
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
                contract_version: 2,
                offline: true,
                sync_supported: false,
                cloud_ai_supported: false,
                local_ai_provider: app.analysis_label().into(),
            }));
        }
    };
    Ok(CommandResponse::Material(Box::new(material.into())))
}
