//! Deterministic Rust → TS generator, following M0 Specta export.
use specta::Types;
use specta_typescript::Typescript;
use std::path::PathBuf;
use vemi_contract::{
    CommandError, CommandRequest, CommandResponse, MaterialChanged, StorageCommand, StorageFinding,
    StorageResult, SyncProgress,
};
fn main() {
    let types = Types::default()
        .register::<CommandRequest>()
        .register::<CommandResponse>()
        .register::<CommandError>()
        .register::<MaterialChanged>()
        .register::<SyncProgress>()
        .register::<StorageCommand>()
        .register::<StorageFinding>()
        .register::<StorageResult>();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../bindings");
    std::fs::create_dir_all(&root).expect("bindings directory");
    let check = std::env::args().any(|arg| arg == "--check");
    let target = root.join(if check {
        "types.generated.ts"
    } else {
        "types.ts"
    });
    Typescript::default()
        .export_to(&target, &types, specta_serde::Format)
        .expect("export types");
    if check {
        let expected =
            std::fs::read(root.join("types.ts")).expect("committed bindings/types.ts required");
        let generated = std::fs::read(target).expect("generated types");
        assert!(
            expected == generated,
            "Generated bindings drift; regenerate and commit"
        );
    }
}
