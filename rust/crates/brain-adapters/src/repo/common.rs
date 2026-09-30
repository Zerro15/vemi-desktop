//! Общие помощники репозиториев: преобразования значений и ошибок.

use chrono::{DateTime, Local, NaiveDate, TimeZone};

use brain_core::error::{DomainError, Result};
use brain_core::id::Id;
use brain_core::model::{Actor, CandidateKind, QueueState, SourceKind, TaskStatus};

pub(crate) fn storage_err(e: rusqlite::Error) -> DomainError {
    DomainError::Storage(e.to_string())
}

pub(crate) fn json_err(e: serde_json::Error) -> DomainError {
    DomainError::Storage(format!("json: {e}"))
}

pub(crate) fn parse_id(s: &str) -> Result<Id> {
    s.parse::<Id>()
        .map_err(|e| DomainError::Storage(format!("id {s}: {e}")))
}

pub(crate) fn to_epoch(dt: DateTime<Local>) -> i64 {
    dt.timestamp()
}

pub(crate) fn from_epoch(secs: i64) -> Result<DateTime<Local>> {
    Local
        .timestamp_opt(secs, 0)
        .single()
        .ok_or_else(|| DomainError::Storage(format!("некорректная метка времени: {secs}")))
}

pub(crate) fn date_to_str(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub(crate) fn date_from_str(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|e| DomainError::Storage(format!("дата {s}: {e}")))
}

pub(crate) fn unknown(kind: &str, value: &str) -> DomainError {
    DomainError::Storage(format!("неизвестное значение {kind}: {value}"))
}

/// Преобразование доменной ошибки в ошибку rusqlite (для замыканий `query_map`).
pub(crate) fn to_sql(e: DomainError) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

pub(crate) fn source_to_str(s: SourceKind) -> &'static str {
    match s {
        SourceKind::Telegram => "telegram",
        SourceKind::Hotkey => "hotkey",
        SourceKind::File => "file",
        SourceKind::Voice => "voice",
    }
}

pub(crate) fn source_from_str(s: &str) -> Result<SourceKind> {
    Ok(match s {
        "telegram" => SourceKind::Telegram,
        "hotkey" => SourceKind::Hotkey,
        "file" => SourceKind::File,
        "voice" => SourceKind::Voice,
        other => return Err(unknown("source", other)),
    })
}

pub(crate) fn kind_to_str(k: CandidateKind) -> &'static str {
    match k {
        CandidateKind::Task => "task",
        CandidateKind::Event => "event",
        CandidateKind::Note => "note",
    }
}

pub(crate) fn kind_from_str(s: &str) -> Result<CandidateKind> {
    Ok(match s {
        "task" => CandidateKind::Task,
        "event" => CandidateKind::Event,
        "note" => CandidateKind::Note,
        other => return Err(unknown("kind", other)),
    })
}

pub(crate) fn state_to_str(s: QueueState) -> &'static str {
    match s {
        QueueState::Pending => "pending",
        QueueState::Approved => "approved",
        QueueState::Rejected => "rejected",
        QueueState::Edited => "edited",
        QueueState::Synced => "synced",
        QueueState::Failed => "failed",
    }
}

pub(crate) fn state_from_str(s: &str) -> Result<QueueState> {
    Ok(match s {
        "pending" => QueueState::Pending,
        "approved" => QueueState::Approved,
        "rejected" => QueueState::Rejected,
        "edited" => QueueState::Edited,
        "synced" => QueueState::Synced,
        "failed" => QueueState::Failed,
        other => return Err(unknown("state", other)),
    })
}

pub(crate) fn task_status_to_str(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Open => "open",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
    }
}

pub(crate) fn task_status_from_str(s: &str) -> Result<TaskStatus> {
    Ok(match s {
        "open" => TaskStatus::Open,
        "done" => TaskStatus::Done,
        "cancelled" => TaskStatus::Cancelled,
        other => return Err(unknown("task status", other)),
    })
}

pub(crate) fn actor_to_str(a: Actor) -> &'static str {
    match a {
        Actor::User => "user",
        Actor::System => "system",
        Actor::Agent => "agent",
    }
}

pub(crate) fn actor_from_str(s: &str) -> Result<Actor> {
    Ok(match s {
        "user" => Actor::User,
        "system" => Actor::System,
        "agent" => Actor::Agent,
        other => return Err(unknown("actor", other)),
    })
}
