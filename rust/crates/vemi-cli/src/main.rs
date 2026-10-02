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
    let app = vemi_runtime::open(args.vault)?;
    let value = match args.command {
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
        Ok(value) => println!("{value}"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
