use crate::{Error, Result};
use jiff::{Span, Timestamp, civil::Date, tz::TimeZone};
use resona_library::Library;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DuePeriod {
    pub start: i64,
    pub end: i64,
    pub day: String,
    pub key: String,
}

pub(crate) fn parse_time(value: &str) -> Option<(i8, i8)> {
    let b = value.as_bytes();
    if b.len() != 5 || b[2] != b':' || !b[..2].iter().chain(&b[3..]).all(u8::is_ascii_digit) {
        return None;
    }
    let h = value[..2].parse::<i8>().ok()?;
    let m = value[3..].parse::<i8>().ok()?;
    (h < 24 && m < 60).then_some((h, m))
}

pub(crate) fn local_date(now: i64) -> Result<Date> {
    Ok(Timestamp::from_millisecond(now)?
        .to_zoned(TimeZone::system())
        .date())
}
pub(crate) fn midnight(date: Date) -> Result<i64> {
    Ok(date
        .at(0, 0, 0, 0)
        .to_zoned(TimeZone::system())?
        .timestamp()
        .as_millisecond())
}

/// Use civil days rather than subtracting 24h across DST boundaries.
/// jiff's compatible disambiguation matches JavaScript Date in gaps and folds.
pub fn due_period(
    period: &str,
    time: &str,
    weekday: u8,
    since: i64,
    now: i64,
) -> Result<Option<DuePeriod>> {
    if !matches!(period, "daily" | "weekly") || weekday > 6 {
        return Ok(None);
    }
    let Some((hour, minute)) = parse_time(time) else {
        return Ok(None);
    };
    let weekly = period == "weekly";
    let mut date = local_date(now)?;
    if weekly {
        let offset = (7 + date.weekday().to_sunday_zero_offset() - weekday as i8) % 7;
        date = date.checked_sub(Span::new().days(offset))?;
    }
    let at = |date: Date| -> Result<i64> {
        Ok(date
            .at(hour, minute, 0, 0)
            .to_zoned(TimeZone::system())?
            .timestamp()
            .as_millisecond())
    };
    let mut end = at(date)?;
    if end > now {
        date = date.checked_sub(Span::new().days(if weekly { 7 } else { 1 }))?;
        end = at(date)?;
    }
    if end < since {
        return Ok(None);
    }
    let start = midnight(date.checked_sub(Span::new().days(if weekly { 6 } else { 0 }))?)?;
    Ok(Some(DuePeriod {
        start,
        end,
        day: date.to_string(),
        key: format!("{period}/{date}"),
    }))
}

#[derive(Default)]
pub(crate) struct Gate {
    active: Weak<AtomicBool>,
    retry: HashMap<String, i64>,
}
impl Gate {
    pub fn busy(&self) -> bool {
        self.active.strong_count() != 0
    }
    pub fn cancel(&mut self) {
        if let Some(flag) = self.active.upgrade() {
            flag.store(true, Ordering::Release)
        }
        self.retry.clear();
    }
    pub fn lease(&mut self, lib: &Library) -> Lease {
        let flag = Arc::new(AtomicBool::new(false));
        self.active = Arc::downgrade(&flag);
        Lease {
            cancelled: flag,
            root: lib.root().to_path_buf(),
            preview: lib.is_preview(),
        }
    }
    pub fn should_retry(&self, id: &str, now: i64) -> bool {
        self.retry.get(id).is_none_or(|&after| now >= after)
    }
    pub fn defer(&mut self, id: &str, now: i64, minutes: i64) {
        self.retry
            .insert(id.into(), now.saturating_add(minutes * 60000));
    }
}
pub(crate) struct Lease {
    cancelled: Arc<AtomicBool>,
    root: PathBuf,
    preview: bool,
}
impl Lease {
    pub fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    pub fn check_library(&self, lib: &Library) -> Result<()> {
        self.check()?;
        if self.root != lib.root() || self.preview != lib.is_preview() {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}
