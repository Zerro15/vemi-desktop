//! Отладочный CLI `brain-dev` (M0-13).
//!
//! ```text
//! brain-dev extract "созвон завтра в 15:00"     # только разбор, без БД
//! brain-dev ingest "скинь отчёт до пятницы"     # сохранить и поставить в очередь
//! brain-dev queue list                          # очередь «Разбор»
//! brain-dev queue approve <id> [--at "..."]     # одобрить (можно задать момент)
//! brain-dev queue reject <id>
//! brain-dev audit                               # журнал
//! ```
//!
//! Ведущие флаги: `--db <path>` (по умолчанию `brain-dev.db`), `--json`,
//! `--at <когда>`, `--log-file <path>` (иначе логи в stderr).
//! Уровень логов — переменная `RUST_LOG` (по умолчанию `info`).

use std::error::Error;
use std::process::ExitCode;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::BoxMakeWriter;

use brain_app::{ingest, review};
use brain_core::extract::extract_rule;
use brain_core::id::Id;
use brain_core::model::{Candidate, CandidateKind, QueueItem, QueueState, SourceKind};
use brain_core::ports::Queue;
use brain_runtime::Runtime;

type CliResult = Result<(), Box<dyn Error>>;

/// Разобранные аргументы командной строки.
struct Config {
    db_path: String,
    json: bool,
    at: Option<DateTime<Local>>,
    log_file: Option<String>,
    /// Команда и её аргументы (после ведущих флагов).
    args: Vec<String>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let config = match parse_args() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ошибка аргументов: {e}");
            return ExitCode::FAILURE;
        }
    };
    // Держим guard живым: он отвечает за сброс буфера файлового лога.
    let _log_guard = init_logging(config.log_file.as_deref());

    match run(config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ошибка: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Настроить логирование: в файл (если задан) или в stderr.
fn init_logging(log_file: Option<&str>) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    match log_file {
        Some(path) => match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            Ok(file) => {
                let (writer, guard) = tracing_appender::non_blocking(file);
                let _ = tracing_subscriber::fmt()
                    .with_writer(writer)
                    .with_ansi(false)
                    .with_env_filter(filter)
                    .try_init();
                Some(guard)
            }
            Err(e) => {
                eprintln!("не смог открыть лог-файл {path}: {e}; пишу в stderr");
                let _ = tracing_subscriber::fmt()
                    .with_writer(BoxMakeWriter::new(std::io::stderr))
                    .with_env_filter(filter)
                    .try_init();
                None
            }
        },
        None => {
            let _ = tracing_subscriber::fmt()
                .with_writer(BoxMakeWriter::new(std::io::stderr))
                .with_env_filter(filter)
                .try_init();
            None
        }
    }
}

/// Разобрать **ведущие** флаги; всё после первой команды — её аргументы (текст).
fn parse_args() -> Result<Config, Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut config = Config {
        db_path: "brain-dev.db".to_string(),
        json: false,
        at: None,
        log_file: None,
        args: Vec::new(),
    };

    let i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                config.db_path = args.get(i + 1).ok_or("после --db нужен путь")?.clone();
                args.drain(i..=i + 1);
            }
            "--at" => {
                let value = args.get(i + 1).ok_or("после --at нужно время")?.clone();
                config.at = Some(parse_when(&value)?);
                args.drain(i..=i + 1);
            }
            "--log-file" => {
                config.log_file = Some(
                    args.get(i + 1)
                        .ok_or("после --log-file нужен путь")?
                        .clone(),
                );
                args.drain(i..=i + 1);
            }
            "--json" => {
                config.json = true;
                args.remove(i);
            }
            _ => break,
        }
    }

    config.args = args;
    Ok(config)
}

async fn run(config: Config) -> CliResult {
    let args = &config.args;
    let command = args.first().map(String::as_str).unwrap_or("help");

    match command {
        "extract" => {
            let text = read_text(&args[1..])?;
            let candidates = extract_rule(&text, Local::now(), Id::new());
            print_candidates(&candidates, config.json);
        }
        "ingest" => {
            let text = read_text(&args[1..])?;
            ingest_text(&config.db_path, &text).await?;
        }
        "queue" => match args.get(1).map(String::as_str) {
            Some("list") => queue_list(&config.db_path, config.json)?,
            Some("approve") => decide(&config.db_path, args.get(2), config.at, true)?,
            Some("reject") => decide(&config.db_path, args.get(2), None, false)?,
            _ => return Err("использование: brain-dev queue <list|approve|reject> [id]".into()),
        },
        "audit" => audit_list(&config.db_path)?,
        _ => print_help(),
    }
    Ok(())
}

fn parse_when(value: &str) -> Result<DateTime<Local>, Box<dyn Error>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(value) {
        return Ok(dt.with_timezone(&Local));
    }
    let naive = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
        .or_else(|_| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .map(|d| d.and_hms_opt(0, 0, 0).expect("полночь"))
        })
        .map_err(|_| {
            format!("не разобрал время: {value} (нужно RFC3339 или 'YYYY-MM-DD HH:MM')")
        })?;
    naive
        .and_local_timezone(Local)
        .earliest()
        .ok_or_else(|| format!("некорректное локальное время: {value}").into())
}

fn print_help() {
    println!(
        "brain-dev — отладочный CLI\n\n\
         Использование:\n  \
         brain-dev [флаги] extract <text|--file <path>>\n  \
         brain-dev [флаги] ingest <text|--file <path>>\n  \
         brain-dev [флаги] queue list\n  \
         brain-dev [флаги] queue approve <id> [--at \"YYYY-MM-DD HH:MM\"]\n  \
         brain-dev [флаги] queue reject <id>\n  \
         brain-dev [флаги] audit\n\n\
         Флаги (перед командой): --db <path>, --json, --at <когда>, --log-file <path>\n\
         Логи: stderr или файл; уровень — RUST_LOG (по умолчанию info).\n"
    );
}

/// Текст из аргументов или из файла при `--file`.
fn read_text(args: &[String]) -> Result<String, Box<dyn Error>> {
    if let Some(i) = args.iter().position(|a| a == "--file") {
        let path = args.get(i + 1).ok_or("после --file нужен путь")?;
        return Ok(std::fs::read_to_string(path)?);
    }
    let text = args.join(" ");
    if text.trim().is_empty() {
        return Err("нужен текст (аргументом или через --file)".into());
    }
    Ok(text)
}

async fn ingest_text(db_path: &str, text: &str) -> CliResult {
    let rt = Runtime::open(db_path)?;
    let item = rt.new_raw_item(text, SourceKind::Hotkey);

    let queued = ingest::ingest(
        &item,
        &rt.raw_items,
        &rt.queue,
        &rt.engine,
        &rt.audit,
        &rt.db,
        &rt.clock,
    )
    .await?;

    if queued.is_empty() {
        println!("(ничего не извлечено)");
        return Ok(());
    }
    println!("в очередь поставлено: {}", queued.len());
    for q in &queued {
        print_queue_item(q);
    }
    Ok(())
}

fn queue_list(db_path: &str, json: bool) -> CliResult {
    let rt = Runtime::open(db_path)?;
    let items = rt.queue.list_by_state(QueueState::Pending)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(());
    }
    if items.is_empty() {
        println!("очередь пуста");
        return Ok(());
    }
    println!("в очереди: {}", items.len());
    for q in &items {
        print_queue_item(q);
    }
    Ok(())
}

fn decide(
    db_path: &str,
    id: Option<&String>,
    at: Option<DateTime<Local>>,
    approve: bool,
) -> CliResult {
    let id: Id = id
        .ok_or("нужен id кандидата")?
        .parse()
        .map_err(|_| "неверный id")?;
    let rt = Runtime::open(db_path)?;

    let outcome = if approve {
        review::approve(
            id, at, &rt.queue, &rt.tasks, &rt.events, &rt.audit, &rt.db, &rt.clock,
        )?
    } else {
        review::reject(id, &rt.queue, &rt.audit, &rt.db, &rt.clock)?
    };

    match outcome {
        review::Outcome::Task(tid) => println!("✓ задача создана: {tid}"),
        review::Outcome::Event(eid) => println!("✓ событие создано: {eid}"),
        review::Outcome::Rejected => println!("✗ отклонено"),
        review::Outcome::Edited => println!("✎ изменено"),
    }
    Ok(())
}

fn audit_list(db_path: &str) -> CliResult {
    let rt = Runtime::open(db_path)?;
    let entries = rt.audit.list()?;
    if entries.is_empty() {
        println!("журнал пуст");
        return Ok(());
    }
    for e in &entries {
        let target = e
            .entity_id
            .map(|i| short(&i.to_string()))
            .unwrap_or_else(|| "-".into());
        println!(
            "{} {:<14} {:<10} {}",
            e.ts.format("%Y-%m-%d %H:%M"),
            e.action,
            target,
            e.payload.as_deref().unwrap_or("")
        );
    }
    Ok(())
}

fn print_queue_item(q: &QueueItem) {
    let c = &q.candidate;
    println!(
        "[{}] {} {} {}",
        short(&q.id().to_string()),
        kind_ru(c.kind),
        c.title,
        describe_time(c)
    );
    println!("      id: {}", q.id());
}

fn print_candidates(candidates: &[Candidate], json: bool) {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(candidates).unwrap_or_default()
        );
        return;
    }
    if candidates.is_empty() {
        println!("(ничего не извлечено)");
        return;
    }
    for c in candidates {
        println!("[{}] {} {}", kind_ru(c.kind), c.title, describe_time(c));
        if !c.alternatives.is_empty() {
            let alts: Vec<String> = c
                .alternatives
                .iter()
                .map(|a| a.format("%Y-%m-%d %H:%M").to_string())
                .collect();
            println!("      варианты: {}", alts.join(", "));
        }
        println!("      уверенность: {:.2}", c.confidence);
    }
}

fn kind_ru(kind: CandidateKind) -> &'static str {
    match kind {
        CandidateKind::Task => "задача",
        CandidateKind::Event => "событие",
        CandidateKind::Note => "заметка",
    }
}

fn describe_time(c: &Candidate) -> String {
    if let Some(p) = c.period {
        return format!("— {}…{}", p.start, p.end);
    }
    if let Some(d) = c.due {
        return format!("— до {d}");
    }
    if let Some(s) = c.start {
        return format!("— {}", s.format("%Y-%m-%d %H:%M"));
    }
    String::new()
}

fn short(id: &str) -> String {
    let total = id.chars().count();
    id.chars().skip(total.saturating_sub(8)).collect()
}
