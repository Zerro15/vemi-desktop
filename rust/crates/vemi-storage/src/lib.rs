//! Markdown vault + rebuildable SQLite/FTS index. Adapted from Grigory's M0.
pub mod db;
mod vault;
pub use vault::Vault;
