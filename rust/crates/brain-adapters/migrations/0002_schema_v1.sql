-- 0002: схема v1.
-- Правило: миграции только добавляем; применённые не редактируем.
-- Время: INTEGER = unix-секунды; даты: TEXT 'YYYY-MM-DD'.
-- У изменяемых сущностей: revision + updated_at + deleted_at (tombstone) — задел под синк.

-- Сырьё из источников (Telegram, голос, файл, hotkey).
CREATE TABLE raw_items (
    id          TEXT PRIMARY KEY,
    source      TEXT NOT NULL,
    external_id TEXT,
    text        TEXT NOT NULL,
    attachments TEXT NOT NULL DEFAULT '[]',   -- JSON-массив
    chat_id     TEXT,
    chat_title  TEXT,
    received_at INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_raw_items_received ON raw_items(received_at);
CREATE UNIQUE INDEX idx_raw_items_external
    ON raw_items(source, external_id) WHERE external_id IS NOT NULL;

-- Кандидаты = очередь «Разбор».
CREATE TABLE candidates (
    id            TEXT PRIMARY KEY,
    raw_item_id   TEXT NOT NULL REFERENCES raw_items(id) ON DELETE CASCADE,
    kind          TEXT NOT NULL,               -- task|event|note
    title         TEXT NOT NULL,
    due           TEXT,                        -- 'YYYY-MM-DD'
    start_at      INTEGER,
    end_at        INTEGER,
    period_start  TEXT,
    period_end    TEXT,
    confidence    REAL NOT NULL,
    alternatives  TEXT NOT NULL DEFAULT '[]',  -- JSON-массив epoch
    evidence      TEXT NOT NULL,
    state         TEXT NOT NULL DEFAULT 'pending', -- pending|approved|rejected|edited|synced|failed
    decided_at    INTEGER,
    note          TEXT,
    created_at    INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_candidates_state ON candidates(state, created_at);
CREATE INDEX idx_candidates_raw_item ON candidates(raw_item_id);

-- Задачи.
CREATE TABLE tasks (
    id          TEXT PRIMARY KEY,
    title       TEXT NOT NULL,
    due         TEXT,
    status      TEXT NOT NULL DEFAULT 'open',  -- open|done|cancelled
    source_item TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    revision    INTEGER NOT NULL DEFAULT 1,
    deleted_at  INTEGER
) STRICT;
CREATE INDEX idx_tasks_due ON tasks(due) WHERE deleted_at IS NULL;

-- События.
CREATE TABLE events (
    id           TEXT PRIMARY KEY,
    title        TEXT NOT NULL,
    start_at     INTEGER NOT NULL,
    end_at       INTEGER NOT NULL,
    location     TEXT,
    participants TEXT NOT NULL DEFAULT '[]',   -- JSON-массив
    source_item  TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    revision     INTEGER NOT NULL DEFAULT 1,
    deleted_at   INTEGER
) STRICT;
CREATE INDEX idx_events_start ON events(start_at) WHERE deleted_at IS NULL;

-- Заметки: ИСТОЧНИК ПРАВДЫ — файлы notes/*.md.
-- В БД живёт только ПРОИЗВОДНЫЙ индекс: путь, хеш содержимого, mtime.
-- Полностью пересобирается из файлов (reindex --rebuild).
CREATE TABLE note_index (
    id           TEXT PRIMARY KEY,
    path         TEXT NOT NULL UNIQUE,      -- относительный путь к .md
    title        TEXT NOT NULL DEFAULT '',
    content_hash TEXT NOT NULL DEFAULT '',  -- sha256 содержимого
    file_mtime   INTEGER NOT NULL DEFAULT 0,
    indexed_at   INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_note_index_path ON note_index(path);

-- Полнотекстовый поиск по заметкам (FTS5). Заполняется индексатором из файлов;
-- триггеров на таблицу заметок нет, потому что таблицы заметок нет — есть файлы.
CREATE VIRTUAL TABLE note_fts USING fts5(
    note_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61'
);

-- Включённые чаты Telegram.
CREATE TABLE chats (
    chat_id  TEXT PRIMARY KEY,
    title    TEXT,
    enabled  INTEGER NOT NULL DEFAULT 1,
    added_at INTEGER NOT NULL
) STRICT;

-- Журнал.
CREATE TABLE audit_log (
    id        TEXT PRIMARY KEY,
    ts        INTEGER NOT NULL,
    actor     TEXT NOT NULL,                   -- user|system|agent
    action    TEXT NOT NULL,
    entity    TEXT NOT NULL,
    entity_id TEXT,
    payload   TEXT
) STRICT;
CREATE INDEX idx_audit_ts ON audit_log(ts);

-- Очередь исходящих side-effect'ов (надёжность, ретраи).
CREATE TABLE outbox (
    id              TEXT PRIMARY KEY,
    created_at      INTEGER NOT NULL,
    kind            TEXT NOT NULL,
    payload         TEXT NOT NULL,
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    state           TEXT NOT NULL DEFAULT 'pending' -- pending|done|failed
) STRICT;
CREATE INDEX idx_outbox_state ON outbox(state, next_attempt_at);

-- Соответствие локальных сущностей и внешних (Google и др.).
CREATE TABLE sync_state (
    provider    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    local_entity TEXT NOT NULL,
    local_id    TEXT NOT NULL,
    revision    INTEGER NOT NULL DEFAULT 1,
    synced_at   INTEGER NOT NULL,
    PRIMARY KEY (provider, external_id)
) STRICT;

-- Заметки хранятся файлами; FTS-таблица выше заполняется индексатором, а не триггерами.
