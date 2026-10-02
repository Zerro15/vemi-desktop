CREATE TABLE materials (
 id TEXT PRIMARY KEY, revision INTEGER NOT NULL CHECK(revision > 0),
 title TEXT NOT NULL, deleted_at TEXT, confirmed INTEGER NOT NULL, snapshot TEXT NOT NULL
);
CREATE VIRTUAL TABLE material_fts USING fts5(material_id UNINDEXED, title, body, metadata, tokenize='unicode61');
CREATE TABLE audit_log (seq INTEGER PRIMARY KEY, material_id TEXT NOT NULL, action TEXT NOT NULL, at TEXT NOT NULL);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
