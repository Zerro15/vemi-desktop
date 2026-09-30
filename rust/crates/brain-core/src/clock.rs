//! Системные часы.

use chrono::{DateTime, Local};

use crate::ports::Clock;

/// Часы, использующие системное время.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Local> {
        Local::now()
    }
}
