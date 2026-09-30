//! Адаптеры I/O: SQLite, Telegram (через релей), Google, llama.cpp, whisper, keychain.
//!
//! Реализуют порты из [`brain_core`]. Наполняются по этапам M0-7+.

pub mod db;
pub mod repo;
pub mod storage;
