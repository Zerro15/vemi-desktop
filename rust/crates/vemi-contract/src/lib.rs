//! Rust DTO → TypeScript boundary and command dispatcher; no Tauri dependency.
mod dto;
mod error;
pub use dto::*;
pub use error::*;
use std::path::PathBuf;
use vemi_app::App;
use vemi_core::{error::DomainError, id::Id, ports::Capture};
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
        CommandRequest::UpdateMaterial(r) => app.update(
            id(&r.id)?,
            revision(r.expected_revision)?,
            r.metadata.into(),
        )?,
        CommandRequest::DeleteMaterial(r) => {
            app.delete(id(&r.id)?, revision(r.expected_revision)?)?
        }
        CommandRequest::ConfirmMaterial(r) => app.confirm(
            id(&r.id)?,
            revision(r.expected_revision)?,
            r.text,
            r.metadata.into(),
            r.actions
                .into_iter()
                .map(|a| (a.kind.into(), a.title))
                .collect(),
        )?,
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
                local_ai_provider: "noop: no model".into(),
            }));
        }
    };
    Ok(CommandResponse::Material(Box::new(material.into())))
}
