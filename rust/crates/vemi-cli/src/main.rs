//! Developer CLI for Vemi Desktop.
//!
//! - No subcommand → interactive shell (`shell::run`) to work with the app without UI.
//! - A subcommand → one-shot action printing JSON (for scripts/automation).
//!
//! Dev-only tool; it goes through the same `vemi-app`/`vemi-storage` boundary as the app.
mod shell;

use clap::{Parser, Subcommand};
use std::{fs, path::PathBuf, time::Instant};
use vemi_core::{error::Result, id::Id, model::Metadata, ports::Capture};
#[derive(Parser)]
struct Args {
    #[arg(long)]
    vault: PathBuf,
    /// Omit for the interactive shell.
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    /// Interactive shell (same as running without a subcommand).
    Shell,
    Backup {
        destination: PathBuf,
    },
    Restore {
        backup: PathBuf,
    },
    MigrateFormat {
        backup: PathBuf,
    },
    /// Generate and measure a synthetic vault in a new directory.
    Benchmark {
        #[arg(long)]
        count: u32,
        #[arg(long, default_value_t = 1729)]
        seed: u64,
        #[arg(long)]
        output: PathBuf,
    },
    /// Read-only by default; --repair rebuilds only cache and preserves old DB files.
    Doctor {
        #[arg(long)]
        repair: bool,
        #[arg(long)]
        json: bool,
    },
    CaptureText {
        title: String,
        text: String,
    },
    CaptureUrl {
        title: String,
        url: String,
        #[arg(default_value = "")]
        text: String,
    },
    CaptureFile {
        title: String,
        path: PathBuf,
    },
    List,
    Get {
        id: Id,
    },
    Search {
        query: String,
    },
    Update {
        id: Id,
        revision: u32,
        title: String,
    },
    Confirm {
        id: Id,
        revision: u32,
        text: String,
    },
    Delete {
        id: Id,
        revision: u32,
    },
    Reanalyze {
        id: Id,
        revision: u32,
    },
}
fn meta(title: String) -> Metadata {
    Metadata {
        title,
        ..Default::default()
    }
}
fn run_one_shot(vault: PathBuf, command: Command) -> Result<serde_json::Value> {
    match &command {
        Command::Benchmark {
            count,
            seed,
            output,
        } => {
            let ids = vemi_storage::generate_fixture(&vault, *count, *seed)?;
            let mut timings = serde_json::Map::new();
            let start = Instant::now();
            drop(vemi_storage::Vault::open(&vault)?);
            timings.insert(
                "fixtureIndexMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            eprintln!("benchmark: fixture indexed");
            let start = Instant::now();
            let vault_handle = vemi_storage::Vault::open(&vault)?;
            timings.insert(
                "coldOpenMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            eprintln!("benchmark: cold open complete");
            let start = Instant::now();
            vault_handle.reindex()?;
            timings.insert(
                "fullReindexMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            eprintln!("benchmark: full reindex complete");
            let start = Instant::now();
            let _ = vault_handle.search("fixture", 10)?;
            timings.insert(
                "ftsSearchMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            eprintln!("benchmark: FTS search complete");
            let start = Instant::now();
            let _ = vault_handle.list(0, 20, false)?;
            timings.insert(
                "listFirstPageMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            eprintln!("benchmark: first page complete");
            let start = Instant::now();
            let _ = vault_handle.get(ids[0])?;
            timings.insert(
                "getMaterialMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            let start = Instant::now();
            let created = vault_handle.capture_text(
                meta("Benchmark update".into()),
                "synthetic benchmark fixture".into(),
            )?;
            timings.insert(
                "captureTextMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            let start = Instant::now();
            let changed = vault_handle.update_metadata(
                created.id,
                created.revision,
                meta("Benchmark updated".into()),
            )?;
            timings.insert(
                "updateMetadataMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            let start = Instant::now();
            let _ = vault_handle.soft_delete(changed.id, changed.revision)?;
            timings.insert(
                "softDeleteMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            drop(vault_handle);
            let start = Instant::now();
            let doctor = vemi_storage::diagnostics::doctor(&vault);
            timings.insert(
                "doctorMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            eprintln!("benchmark: doctor complete");
            for name in ["index.sqlite3", "index.sqlite3-wal", "index.sqlite3-shm"] {
                match fs::remove_file(vault.join(name)) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => return Err(vemi_core::error::DomainError::Storage),
                }
            }
            let start = Instant::now();
            let rebuilt = vemi_storage::Vault::open(&vault)?;
            timings.insert(
                "sqliteRebuildMs".into(),
                serde_json::json!(start.elapsed().as_millis()),
            );
            eprintln!("benchmark: SQLite rebuild complete");
            drop(rebuilt);
            let rust = std::process::Command::new("rustc")
                .arg("--version")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
            let report = serde_json::json!({"seed":seed,"count":count,"profile":"text repeats per item: 8, 32, 128, 16; URL/PDF/image/file metadata; tags/projects; 1% tombstones; 10% confirmed memory","incrementalReconcile":"not implemented","os":std::env::consts::OS,"arch":std::env::consts::ARCH,"rust":rust,"debugBuild":cfg!(debug_assertions),"timings":timings,"doctorFindings":doctor.findings.len()});
            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(output)
                .map_err(|_| vemi_core::error::DomainError::Storage)?;
            use std::io::Write;
            file.write_all(
                &serde_json::to_vec_pretty(&report)
                    .map_err(|_| vemi_core::error::DomainError::Corrupt)?,
            )
            .map_err(|_| vemi_core::error::DomainError::Storage)?;
            file.sync_all()
                .map_err(|_| vemi_core::error::DomainError::Storage)?;
            return Ok(report);
        }
        Command::Backup { destination } => {
            return serde_json::to_value(vemi_storage::backup::backup(&vault, destination)?)
                .map_err(|_| vemi_core::error::DomainError::Corrupt);
        }
        Command::Restore { backup } => {
            vemi_storage::backup::restore(backup, &vault)?;
            return Ok(serde_json::json!({"restored":true}));
        }
        Command::MigrateFormat { backup } => {
            vemi_storage::backup::migrate_legacy(&vault, backup)?;
            return Ok(serde_json::json!({"vaultFormat":1}));
        }
        _ => {}
    }
    if let Command::Doctor { repair, json } = &command {
        if *repair {
            vemi_storage::Vault::repair_index(&vault)?;
        }
        let report = vemi_storage::diagnostics::doctor(&vault);
        if *json {
            return serde_json::to_value(report)
                .map_err(|_| vemi_core::error::DomainError::Corrupt);
        }
        for f in &report.findings {
            println!(
                "{} [{}] {} {}",
                f.level,
                f.code,
                f.material_id.as_deref().unwrap_or(""),
                f.message
            );
        }
        println!("Проверено материалов: {}", report.materials);
        if !report.healthy() {
            std::process::exit(2);
        }
        return Ok(serde_json::Value::Null);
    }
    let app = vemi_runtime::open(vault)?;
    let value = match command {
        Command::Shell
        | Command::Doctor { .. }
        | Command::Backup { .. }
        | Command::Restore { .. }
        | Command::MigrateFormat { .. }
        | Command::Benchmark { .. } => unreachable!(),
        Command::CaptureText { title, text } => {
            serde_json::to_value(app.capture(Capture::Text {
                metadata: meta(title),
                body: text,
            })?)
        }
        Command::CaptureUrl { title, url, text } => {
            serde_json::to_value(app.capture(Capture::Url {
                metadata: meta(title),
                url,
                body: text,
            })?)
        }
        Command::CaptureFile { title, path } => {
            serde_json::to_value(app.capture(Capture::File {
                metadata: meta(title),
                path,
            })?)
        }
        Command::List => serde_json::to_value(app.list(0, 100, false)?),
        Command::Get { id } => serde_json::to_value(app.get(id)?),
        Command::Search { query } => serde_json::to_value(app.search(&query, 100)?),
        Command::Update {
            id,
            revision,
            title,
        } => {
            let mut metadata = app.get(id)?.metadata;
            metadata.title = title;
            serde_json::to_value(app.update(id, revision, metadata)?)
        }
        Command::Confirm { id, revision, text } => {
            let current = app.get(id)?;
            // A one-shot confirm edits the memory text; it must not silently
            // remove actions that were already explicitly accepted.
            let actions = current.actions.iter().map(shell::draft_from).collect();
            serde_json::to_value(app.confirm(id, revision, text, current.metadata, actions)?)
        }
        Command::Delete { id, revision } => serde_json::to_value(app.delete(id, revision)?),
        Command::Reanalyze { id, revision } => serde_json::to_value(app.reanalyze(id, revision)?),
    };
    value.map_err(|_| vemi_core::error::DomainError::Corrupt)
}
fn main() {
    let args = Args::parse();
    let vault = args.vault.clone();
    let result = match args.command {
        None | Some(Command::Shell) => shell::run(&vault).map(|()| serde_json::Value::Null),
        Some(command) => run_one_shot(vault, command),
    };
    match result {
        Ok(value) if !value.is_null() => println!("{value}"),
        Ok(_) => {}
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
