//! Interactive dev shell for Vemi Desktop.
//!
//! Lets you work with the app at the full-application level (capture, review, memory,
//! search, policy, diagnostics) even when the UI is behind the backend. Dev-only helper;
//! it calls the same `vemi-app`/`vemi-storage` boundary as the app. Nothing happens
//! automatically — every action is an explicit command.

use std::{
    io::{self, Write},
    path::Path,
};
use vemi_app::App;
use vemi_core::{
    error::{DomainError, Result},
    id::Id,
    model::{ActionDraft, ActionKind, DerivedAction, Material, MaterialKind, Metadata, SyncState},
    ports::Capture,
};

/// Run the interactive shell against `vault`.
pub fn run(vault: &Path) -> Result<()> {
    let mut context = Some(vemi_runtime::open_with_storage(vault)?);
    println!("Vemi dev shell — работа с приложением без UI (dev-only).");
    println!("Vault: {}", vault.display());
    println!("Введите `help` для списка команд, `quit` для выхода.");

    let stdin = io::stdin();
    loop {
        print!("vemi> ");
        io::stdout().flush().ok();
        let mut line = String::new();
        if stdin.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let tokens = match tokenize(line.trim()) {
            Ok(tokens) => tokens,
            Err(error) => {
                println!("ошибка: {error}");
                continue;
            }
        };
        if tokens.is_empty() {
            continue;
        }
        match tokens[0].as_str() {
            "quit" | "exit" => break,
            "help" | "?" => print_help(),
            "doctor" if tokens.iter().any(|token| token == "--repair") => {
                // The explicit repair needs the exclusive writer lock. Close the
                // current app first, then reopen the same Vault for this session.
                drop(context.take());
                let repair = vemi_storage::Vault::repair_index(vault);
                context = Some(vemi_runtime::open_with_storage(vault)?);
                match repair {
                    Ok(()) => {
                        println!("индекс пересобран");
                        print_diagnosis(&context.as_ref().expect("reopened Vault").1.diagnose());
                    }
                    Err(error) => println!("ошибка: {error}"),
                }
            }
            _ => {
                let (app, storage) = context.as_ref().expect("open Vault");
                if let Err(error) = dispatch(app, storage, &tokens) {
                    println!("ошибка: {error}");
                }
            }
        }
    }
    Ok(())
}

fn dispatch(app: &App, storage: &vemi_storage::Vault, tokens: &[String]) -> Result<()> {
    match tokens[0].as_str() {
        "status" => {
            println!("провайдер анализа: {}", app.analysis_label());
            println!("сеть: нет (offline)  sync: нет  cloud AI: нет");
        }
        "list" => {
            let inbox = tokens.iter().any(|t| t == "--inbox");
            let memory = tokens.iter().any(|t| t == "--memory");
            let items = if inbox {
                app.inbox(0, 100)?
            } else {
                app.list(0, 100, memory)?
            };
            print!("{}", render_list(&items));
        }
        "show" | "get" => {
            let id = parse_id(tokens.get(1))?;
            print!("{}", render_material(&app.get(id)?));
        }
        "search" => {
            let query = tokens[1..].join(" ");
            if query.trim().is_empty() {
                return Err(DomainError::Invalid("нужен запрос поиска".into()));
            }
            print!("{}", render_list(&app.search(&query, 100)?));
        }
        "capture" => dispatch_capture(app, tokens)?,
        "update" => {
            let id = parse_id(tokens.get(1))?;
            let title = tokens[2..].join(" ");
            let current = app.get(id)?;
            let mut metadata = current.metadata.clone();
            metadata.title = title;
            let updated = app.update(id, current.revision, metadata)?;
            println!("обновлён: rev {}", updated.revision);
        }
        "confirm" => dispatch_confirm(app, tokens)?,
        "delete" => {
            let id = parse_id(tokens.get(1))?;
            let current = app.get(id)?;
            app.delete(id, current.revision)?;
            println!("удалён (tombstone)");
        }
        "analyze" => {
            let id = parse_id(tokens.get(1))?;
            let current = app.get(id)?;
            let analyzed = app.reanalyze(id, current.revision)?;
            print!("{}", render_material(&analyzed));
        }
        "policy" => dispatch_policy(app, tokens)?,
        "ai" => {
            let id = parse_id(tokens.get(1))?;
            let current = app.get(id)?;
            match app.request_cloud_ai(id, current.revision) {
                Ok(m) => print!("{}", render_material(&m)),
                Err(error) => println!("недоступно: {error}"),
            }
        }
        "original" => {
            let id = parse_id(tokens.get(1))?;
            let material = app.get(id)?;
            let bytes = app.read_original(id)?;
            let name = material
                .original_name
                .clone()
                .unwrap_or_else(|| "file".into());
            println!(
                "{name} · {} КБ",
                (bytes.len() as f64 / 1024.0).ceil() as u64
            );
            let preview: String = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)])
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .take(600)
                .collect();
            if !preview.trim().is_empty() {
                println!("{preview}");
            }
        }
        "doctor" => {
            print_diagnosis(&storage.diagnose());
        }
        "backup" => {
            let destination = tokens
                .get(1)
                .ok_or_else(|| DomainError::Invalid("нужен путь назначения".into()))?;
            let manifest = storage.backup(Path::new(destination))?;
            println!("бэкап: {} файлов", manifest.entries.len());
        }
        other => println!("неизвестная команда: {other} (см. help)"),
    }
    Ok(())
}

fn print_diagnosis(report: &vemi_storage::diagnostics::Report) {
    for finding in &report.findings {
        println!(
            "{} [{}] {} {}",
            finding.level,
            finding.code,
            finding.material_id.as_deref().unwrap_or(""),
            finding.message
        );
    }
    println!(
        "проверено материалов: {}  находок: {}",
        report.materials,
        report.findings.len()
    );
}

/// `capture` повторяет поведение приложения: весь текст идёт в `body`, а название
/// выводится автоматически (первая строка) или задаётся через `--title`.
fn dispatch_capture(app: &App, tokens: &[String]) -> Result<()> {
    let kind = tokens.get(1).map(String::as_str).unwrap_or("");
    let args: Vec<String> = tokens.iter().skip(2).cloned().collect();
    let (title_override, positional) = split_title_flag(&args);
    match kind {
        "text" => {
            let body = positional.join(" ").trim().to_string();
            if body.is_empty() {
                return Err(DomainError::Invalid("нужен текст".into()));
            }
            let title = title_override.unwrap_or_else(|| auto_title(&body));
            let m = app.capture(Capture::Text {
                metadata: meta(&title),
                body,
            })?;
            print!("{}", render_material(&m));
        }
        "url" => {
            let url = positional
                .first()
                .ok_or_else(|| DomainError::Invalid("нужен URL".into()))?
                .clone();
            let body = positional.get(1..).unwrap_or(&[]).join(" ");
            let title = title_override
                .unwrap_or_else(|| auto_title(if body.trim().is_empty() { &url } else { &body }));
            let m = app.capture(Capture::Url {
                metadata: meta(&title),
                url,
                body,
            })?;
            print!("{}", render_material(&m));
        }
        "file" => {
            let path = positional
                .first()
                .ok_or_else(|| DomainError::Invalid("нужен путь к файлу".into()))?
                .clone();
            let title = title_override.unwrap_or_else(|| "Локальный файл".to_string());
            let m = app.capture(Capture::File {
                metadata: meta(&title),
                path: path.into(),
            })?;
            print!("{}", render_material(&m));
        }
        other => println!("capture: неизвестный тип `{other}` (text|url|file)"),
    }
    Ok(())
}

/// Отделяет `--title "…"` от позиционных аргументов (название необязательно, как в UI).
fn split_title_flag(args: &[String]) -> (Option<String>, Vec<String>) {
    let mut title = None;
    let mut positional = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--title"
            && let Some(value) = args.get(i + 1)
        {
            title = Some(value.clone());
            i += 2;
            continue;
        }
        positional.push(args[i].clone());
        i += 1;
    }
    (title, positional)
}

/// Первая строка текста (до 200 символов) — повторяет автоматическое название в UI.
fn auto_title(text: &str) -> String {
    text.trim()
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(200)
        .collect()
}

fn dispatch_confirm(app: &App, tokens: &[String]) -> Result<()> {
    let id = parse_id(tokens.get(1))?;
    let accept = tokens.iter().any(|t| t == "--accept");
    let text: String = tokens[2..]
        .iter()
        .filter(|t| *t != "--accept")
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let current = app.get(id)?;
    let memory_text = if text.trim().is_empty() {
        current
            .confirmed
            .as_ref()
            .map(|m| m.text.clone())
            .unwrap_or_else(|| current.body.clone())
    } else {
        text
    };
    let mut actions: Vec<ActionDraft> = current.actions.iter().map(draft_from).collect();
    if accept {
        for suggestion in &current.analysis.suggested_actions {
            // Confirm matches retained action IDs by these semantic fields.
            // Avoid offering an already-accepted action a second time.
            if !actions.iter().any(|existing| {
                existing.kind == suggestion.kind
                    && existing.title == suggestion.title
                    && existing.due == suggestion.due
                    && existing.start == suggestion.start
                    && existing.end == suggestion.end
            }) {
                actions.push(draft_from(suggestion));
            }
        }
    }
    let confirmed = app.confirm(
        id,
        current.revision,
        memory_text,
        current.metadata.clone(),
        actions,
    )?;
    println!(
        "подтверждено: rev {}  действий: {}",
        confirmed.revision,
        confirmed.actions.len()
    );
    print!("{}", render_material(&confirmed));
    Ok(())
}

fn dispatch_policy(app: &App, tokens: &[String]) -> Result<()> {
    let id = parse_id(tokens.get(1))?;
    let current = app.get(id)?;
    if tokens.len() <= 2 {
        println!(
            "policy: sync={} ai={}",
            current.policy.sync_allowed, current.policy.cloud_ai_allowed
        );
        return Ok(());
    }
    let mut policy = current.policy;
    let mut i = 2;
    while i + 1 < tokens.len() {
        let on = matches!(tokens[i + 1].as_str(), "on" | "true" | "1");
        match tokens[i].as_str() {
            "sync" => policy.sync_allowed = on,
            "ai" | "cloudai" => policy.cloud_ai_allowed = on,
            other => println!("policy: неизвестный флаг `{other}` (sync|ai)"),
        }
        i += 2;
    }
    let updated = app.set_policy(id, current.revision, policy)?;
    println!(
        "policy: sync={} ai={} (rev {})",
        updated.policy.sync_allowed, updated.policy.cloud_ai_allowed, updated.revision
    );
    Ok(())
}

fn print_help() {
    println!(
        "\
Команды (явные, ничего не происходит само):
  status                          провайдер анализа и доступность сети/sync/AI
  list [--inbox|--memory]         список материалов
  show <id>                       карточка материала: анализ, предложения, память, действия
  search <запрос...>              поиск по тексту
  capture text \"<текст...>\" [--title \"Название\"]
  capture url  \"<url>\" [\"<текст...>\"] [--title \"Название\"]
  capture file \"<путь>\" [--title \"Название\"]
  analyze <id>                    извлечь/обновить анализ (правила, локально)
  confirm <id> [текст...] [--accept]   подтвердить в памяти; --accept добавит предложенные действия
  update <id> <заголовок...>      изменить заголовок
  delete <id>                     мягкое удаление (tombstone)
  policy <id> [sync on|off] [ai on|off]
  ai <id>                         запросить cloud AI (сейчас not_supported)
  original <id>                   сведения об оригинале файла
  doctor [--repair]               проверка/пересборка индекса
  backup <назначение>             резервная копия Vault
  help | quit

Совет: строки в кавычках сохраняются целиком, напр. capture text \"скинь отчёт до пятницы\".\nОбратная косая черта в путях сохраняется; кавычку внутри аргумента укажите дважды.\nНазвание выводится автоматически из текста (как в UI); своё — через --title."
    );
}

// --- Rendering -------------------------------------------------------------

fn meta(title: &str) -> Metadata {
    Metadata {
        title: title.to_string(),
        ..Default::default()
    }
}

fn parse_id(value: Option<&String>) -> Result<Id> {
    require(value, "нужен id")?
        .parse()
        .map_err(|_| DomainError::Invalid("неверный id".into()))
}

fn require<'a>(value: Option<&'a String>, message: &str) -> Result<&'a str> {
    value
        .map(String::as_str)
        .ok_or_else(|| DomainError::Invalid(message.into()))
}

pub(crate) fn draft_from(action: &DerivedAction) -> ActionDraft {
    ActionDraft {
        kind: action.kind,
        title: action.title.clone(),
        due: action.due,
        start: action.start,
        end: action.end,
        confidence: action.confidence,
        evidence: action.evidence.clone(),
    }
}

fn kind_label(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Task => "Задача",
        ActionKind::Event => "Событие",
        ActionKind::Note => "Заметка",
    }
}

fn material_kind(kind: MaterialKind) -> &'static str {
    match kind {
        MaterialKind::Text => "text",
        MaterialKind::Url => "url",
        MaterialKind::Pdf => "pdf",
        MaterialKind::Image => "image",
        MaterialKind::File => "file",
    }
}

fn sync_label(state: SyncState) -> &'static str {
    match state {
        SyncState::Local => "local",
        SyncState::Dirty => "dirty",
        SyncState::Synced => "synced",
    }
}

fn short(id: Id) -> String {
    id.to_string().chars().take(8).collect()
}

fn action_line(action: &DerivedAction) -> String {
    let mut s = format!("[{}] {}", kind_label(action.kind), action.title);
    if let Some(due) = action.due {
        s.push_str(&format!(" — до {due}"));
    }
    if let Some(start) = action.start {
        s.push_str(&format!(" — {}", start.format("%Y-%m-%d %H:%M UTC")));
    }
    if let Some(end) = action.end {
        s.push_str(&format!(" … {}", end.format("%Y-%m-%d %H:%M UTC")));
    }
    if action.confidence > 0 {
        s.push_str(&format!(" (уверенность {}%)", action.confidence));
    }
    s
}

fn render_list(items: &[Material]) -> String {
    if items.is_empty() {
        return "пусто\n".into();
    }
    let mut s = String::new();
    for m in items {
        s.push_str(&format!(
            "[{}] {} — {} (rev {}, {}, предложений: {})\n",
            material_kind(m.kind),
            short(m.id),
            m.metadata.title,
            m.revision,
            sync_label(m.sync_state),
            m.analysis.suggested_actions.len()
        ));
    }
    s
}

fn render_material(m: &Material) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "# {} [{} rev {}]\n",
        m.metadata.title,
        material_kind(m.kind),
        m.revision
    ));
    s.push_str(&format!("id: {}\n", m.id));
    s.push_str(&format!(
        "создан: {}  обновлён: {}\n",
        m.created_at.to_rfc3339(),
        m.updated_at.to_rfc3339()
    ));
    if let Some(deleted) = m.deleted_at {
        s.push_str(&format!("удалён: {}\n", deleted.to_rfc3339()));
    }
    s.push_str(&format!(
        "policy: sync={} ai={}  syncState={}\n",
        m.policy.sync_allowed,
        m.policy.cloud_ai_allowed,
        sync_label(m.sync_state)
    ));
    if !m.metadata.category.is_empty()
        || !m.metadata.project.is_empty()
        || !m.metadata.tags.is_empty()
    {
        s.push_str(&format!(
            "организация: category={} project={} tags={}\n",
            m.metadata.category,
            m.metadata.project,
            m.metadata.tags.join(",")
        ));
    }
    s.push_str(&format!("— анализ ({})\n", m.analysis.provider));
    if !m.analysis.summary.is_empty() {
        s.push_str(&format!("  {}\n", m.analysis.summary));
    }
    if m.analysis.suggested_actions.is_empty() {
        s.push_str("  (предложений нет)\n");
    }
    for action in &m.analysis.suggested_actions {
        s.push_str(&format!("  • {}\n", action_line(action)));
    }
    if let Some(memory) = &m.confirmed {
        s.push_str(&format!(
            "— память ({})\n  {}\n",
            memory.confirmed_at.to_rfc3339(),
            memory.text
        ));
    }
    if !m.actions.is_empty() {
        s.push_str("— действия\n");
        for action in &m.actions {
            s.push_str(&format!("  • {}\n", action_line(action)));
        }
    }
    let body = if !m.body.is_empty() {
        &m.body
    } else {
        &m.extracted_text
    };
    if !body.is_empty() {
        let preview: String = body.chars().take(300).collect();
        s.push_str(&format!("— тело\n  {preview}\n"));
    }
    s
}

/// Split a line into tokens, honouring double quotes (`"много слов"`).
/// Backslashes are literal so Windows paths retain their UNC prefix and trailing slash.
/// Inside a quoted argument, double a quote (`""`) to include one literal quote.
fn tokenize(line: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut token_started = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if quoted && chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    quoted = !quoted;
                }
                token_started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if token_started {
                    out.push(std::mem::take(&mut current));
                    token_started = false;
                }
            }
            c => {
                current.push(c);
                token_started = true;
            }
        }
    }
    if quoted {
        return Err(DomainError::Invalid("кавычки не закрыты".into()));
    }
    if token_started {
        out.push(current);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_keeps_quoted_spans() {
        assert_eq!(
            tokenize("capture text \"Планёрка\" \"обсудить релиз\"").unwrap(),
            vec![
                "capture".to_string(),
                "text".to_string(),
                "Планёрка".to_string(),
                "обсудить релиз".to_string(),
            ]
        );
    }

    #[test]
    fn tokenize_splits_plain_words() {
        assert_eq!(
            tokenize("list --inbox").unwrap(),
            vec!["list".to_string(), "--inbox".to_string()]
        );
    }

    #[test]
    fn title_flag_is_separated_from_positional_args() {
        let args = vec![
            "скинь отчёт".to_string(),
            "--title".to_string(),
            "Отчёты".to_string(),
        ];
        let (title, positional) = split_title_flag(&args);
        assert_eq!(title.as_deref(), Some("Отчёты"));
        assert_eq!(positional, vec!["скинь отчёт".to_string()]);
    }

    #[test]
    fn auto_title_is_first_line_capped() {
        assert_eq!(
            auto_title("Встреча завтра в 5\nвторая строка"),
            "Встреча завтра в 5"
        );
        assert_eq!(auto_title("  \n строка "), "строка");
        assert_eq!(auto_title(&"я".repeat(500)).chars().count(), 200);
    }

    #[test]
    fn tokenizer_supports_empty_and_escaped_quoted_arguments() {
        assert_eq!(
            tokenize(r#"update abc "" "quote: ""hello"" and \ path""#).unwrap(),
            vec!["update", "abc", "", r#"quote: "hello" and \ path"#]
        );
    }

    #[test]
    fn tokenizer_preserves_windows_paths_and_trailing_backslashes() {
        assert_eq!(
            tokenize(r#"capture file "\\server\share\file.txt""#).unwrap(),
            vec!["capture", "file", r"\\server\share\file.txt"]
        );
        assert_eq!(tokenize(r#"backup "D:\""#).unwrap(), vec!["backup", r"D:\"]);
        assert_eq!(
            tokenize(r#"backup "D:\Vemi Backups\""#).unwrap(),
            vec!["backup", r"D:\Vemi Backups\"]
        );
    }

    #[test]
    fn tokenizer_preserves_leading_literal_quote_before_whitespace() {
        assert_eq!(
            tokenize(r#"capture text """ hello""""#).unwrap(),
            vec!["capture", "text", "\" hello\""]
        );
        assert_eq!(
            tokenize(r#"capture text """#).unwrap(),
            vec!["capture", "text", ""]
        );
    }

    #[test]
    fn tokenizer_rejects_unclosed_quotes() {
        let error = tokenize("capture text \"незакрыто").unwrap_err();
        assert!(error.to_string().contains("кавычки не закрыты"));
    }
}
