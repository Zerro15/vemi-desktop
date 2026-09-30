//! Генерация TS-типов контракта (specta).
//!
//! ```text
//! cargo run -p brain-contract --example export-bindings
//! ```
//!
//! По умолчанию пишет в `<корень репозитория>/bindings/types.ts`.
//! Команды и события добавятся в M4 (tauri-specta) — тогда биндинг станет полным.

use std::path::PathBuf;

use specta::Types;
use specta_typescript::Typescript;

use brain_contract::{
    ActorDto, AuditEntryDto, CandidateDto, CandidateKindDto, CommandError, ErrorCode, EventDto,
    PeriodDto, QueueItemDto, QueueStateDto, StatusDto, TaskDto, TaskStatusDto,
};

fn main() {
    let types = Types::default()
        .register::<CandidateKindDto>()
        .register::<QueueStateDto>()
        .register::<TaskStatusDto>()
        .register::<ActorDto>()
        .register::<PeriodDto>()
        .register::<CandidateDto>()
        .register::<QueueItemDto>()
        .register::<TaskDto>()
        .register::<EventDto>()
        .register::<AuditEntryDto>()
        .register::<StatusDto>()
        .register::<ErrorCode>()
        .register::<CommandError>();

    let out: PathBuf = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../bindings/types.ts")
        });

    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    Typescript::default()
        .export_to(&out, &types, specta_serde::Format)
        .expect("экспорт TS-типов");
    println!("типы записаны: {}", out.display());
}
