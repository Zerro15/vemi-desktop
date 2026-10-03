//! Small offline developer CLI, based on M0 CLI/use-case architecture.
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use vemi_core::{error::Result, id::Id, model::Metadata, ports::Capture};
#[derive(Parser)]
struct Args {
    #[arg(long)]
    vault: PathBuf,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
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
fn run(args: Args) -> Result<serde_json::Value> {
    if let Command::Doctor { repair, json } = args.command {
        if repair {
            vemi_storage::Vault::repair_index(&args.vault)?;
        }
        let report = vemi_storage::diagnostics::doctor(&args.vault);
        if json {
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
    let app = vemi_runtime::open(args.vault)?;
    let value = match args.command {
        Command::Doctor { .. } => unreachable!(),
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
            let metadata = app.get(id)?.metadata;
            serde_json::to_value(app.confirm(id, revision, text, metadata, vec![])?)
        }
        Command::Delete { id, revision } => serde_json::to_value(app.delete(id, revision)?),
        Command::Reanalyze { id, revision } => serde_json::to_value(app.reanalyze(id, revision)?),
    };
    value.map_err(|_| vemi_core::error::DomainError::Corrupt)
}
fn main() {
    match run(Args::parse()) {
        Ok(value) if !value.is_null() => println!("{value}"),
        Ok(_) => {}
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
