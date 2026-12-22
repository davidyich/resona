use jiff::{
    Span, Timestamp,
    civil::{Date, DateTime, Time},
    tz::TimeZone,
};
use serde_json::Value;
use std::ops::Range;

pub(crate) fn day_offset(day: Date, count: i32) -> Date {
    day.checked_add(Span::new().days(count)).unwrap_or(day)
}

pub(crate) fn monday(day: Date) -> Date {
    day_offset(day, -i32::from(day.weekday().to_monday_zero_offset()))
}

fn distance(first: Date, last: Date) -> i32 {
    first.until(last).map_or(0, |span| span.get_days())
}

pub(super) fn date_time(tz: &TimeZone, millis: i64) -> Option<DateTime> {
    Some(tz.to_datetime(Timestamp::from_millisecond(millis).ok()?))
}

pub(crate) fn local(tz: &TimeZone, day: Date, time: Time) -> Option<i64> {
    Some(
        tz.to_timestamp(day.to_datetime(time))
            .ok()?
            .as_millisecond(),
    )
}

pub(super) fn midnight(tz: &TimeZone, day: Date) -> i64 {
    local(tz, day, Time::MIN).unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Meeting,
    Note,
    Event,
}

#[derive(Clone, Debug)]
pub(super) struct Item {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub instance: Option<Date>,
}

impl Item {
    pub fn overlaps(&self, range: &Range<i64>) -> bool {
        self.start < range.end
            && (self.end > range.start || (self.end == self.start && self.start == range.start))
    }

    fn event(id: &str, data: &Value, instance: Option<Date>) -> Option<Self> {
        let title = data["title"].as_str()?;
        let start = data["start"].as_i64()?;
        let end = data["end"].as_i64()?;
        if id.trim().is_empty()
            || title.trim().is_empty()
            || start >= end
            || Timestamp::from_millisecond(start).is_err()
            || Timestamp::from_millisecond(end).is_err()
        {
            return None;
        }
        Some(Self {
            id: id.into(),
            kind: Kind::Event,
            title: title.into(),
            start,
            end,
            instance,
        })
    }
}

#[derive(Debug)]
enum Frequency {
    Daily,
    Weekly(Vec<i8>),
    Monthly(Month),
    Yearly,
}

#[derive(Debug)]
enum Month {
    SameDay,
    Days(Vec<i8>),
    Weekdays(Vec<i8>, i8),
}

#[derive(Debug)]
struct Rule {
    frequency: Frequency,
    interval: i32,
    count: Option<i32>,
    until: Option<Date>,
}

fn day_key(key: &str) -> Option<Date> {
    let day = key.parse::<Date>().ok()?;
    (day.year() > 0 && day.to_string() == key).then_some(day)
}

fn days(input: &Value, min: i8, max: i8) -> Option<Vec<i8>> {
    let mut list = Vec::new();
    for day in input.as_array()? {
        let number = i8::try_from(day.as_i64()?).ok()?;
        if !(min..=max).contains(&number) || list.contains(&number) {
            return None;
        }
        list.push(number);
    }
    list.sort_unstable();
    (!list.is_empty()).then_some(list)
}

impl Rule {
    fn parse(rule: &Value) -> Option<Self> {
        let interval = i32::try_from(rule["interval"].as_i64()?).ok()?;
        if !(1..=999).contains(&interval) {
            return None;
        }
        let weekdays = rule.get("weekdays");
        let month_days = rule.get("monthDays");
        let ordinal = rule.get("ordinal");
        let plain = weekdays.is_none() && month_days.is_none() && ordinal.is_none();
        let frequency = match rule["frequency"].as_str()? {
            "daily" if plain => Frequency::Daily,
            "weekly" if ordinal.is_none() && month_days.is_none() => {
                Frequency::Weekly(days(weekdays?, 0, 6)?)
            }
            "monthly" if plain => Frequency::Monthly(Month::SameDay),
            "monthly" if month_days.is_none() => {
                let ordinal = i8::try_from(ordinal?.as_i64()?).ok()?;
                if !(-1..=4).contains(&ordinal) {
                    return None;
                }
                Frequency::Monthly(Month::Weekdays(days(weekdays?, 0, 6)?, ordinal))
            }
            "monthly" if weekdays.is_none() && ordinal.is_none() => {
                Frequency::Monthly(Month::Days(days(month_days?, 1, 31)?))
            }
            "yearly" if plain => Frequency::Yearly,
            _ => return None,
        };
        let end = &rule["end"];
        let (count, until) = match end["type"].as_str()? {
            "date" => (None, Some(day_key(end["date"].as_str()?)?)),
            "count" => {
                let count = i32::try_from(end["count"].as_i64()?).ok()?;
                if !(1..=9999).contains(&count) {
                    return None;
                }
                (Some(count), None)
            }
            "never" => (None, None),
            _ => return None,
        };
        Some(Self {
            frequency,
            interval,
            count,
            until,
        })
    }

    // Enumerate dates in the local civil calendar. Count includes deleted
    // occurrences and dates outside the query window.
    fn scheduled(&self, seed: Date, first: Date, last: Date) -> Vec<Date> {
        let mut result = Vec::new();
        let last = self.until.map_or(last, |d| d.min(last));
        let first = first.max(seed);
        if first > last {
            return result;
        }
        let count = self.count.unwrap_or(i32::MAX);
        let stride = self.interval;
        match &self.frequency {
            Frequency::Daily => {
                let start = (distance(seed, first) + stride - 1) / stride;
                let end = (distance(seed, last) / stride + 1).min(count);
                for n in start..end {
                    result.push(day_offset(seed, n * stride));
                }
            }
            Frequency::Weekly(days) => {
                let base = monday(seed);
                let mut offsets = days
                    .iter()
                    .map(|d| i32::from((d + 6) % 7))
                    .collect::<Vec<_>>();
                offsets.sort_unstable();
                let skip = offsets
                    .iter()
                    .filter(|d| **d < distance(base, seed))
                    .count() as i32;
                for week in
                    distance(base, first) / (stride * 7)..=distance(base, last) / (stride * 7)
                {
                    for (n, offset) in offsets.iter().enumerate() {
                        if week * offsets.len() as i32 + n as i32 - skip >= count {
                            return result;
                        }
                        let diff = week * stride * 7 + offset;
                        if diff > distance(base, last) {
                            return result;
                        }
                        let day = day_offset(base, diff);
                        if day >= first {
                            result.push(day);
                        }
                    }
                }
            }
            Frequency::Monthly(_) | Frequency::Yearly => {
                let month_index = |d: Date| i32::from(d.year()) * 12 + i32::from(d.month()) - 1;
                let stride = if matches!(self.frequency, Frequency::Yearly) {
                    stride * 12
                } else {
                    stride
                };
                let initial = month_index(seed);
                let custom = matches!(
                    self.frequency,
                    Frequency::Monthly(Month::Days(_) | Month::Weekdays(_, _))
                );
                let start = if custom && self.count.is_some() {
                    0
                } else {
                    (month_index(first) - initial) / stride
                };
                let mut emitted = if custom { 0 } else { start };
                for n in start..=(month_index(last) - initial) / stride {
                    if emitted >= count {
                        break;
                    }
                    let index = initial + n * stride;
                    let Ok(month) = Date::new(
                        index.div_euclid(12) as i16,
                        (index.rem_euclid(12) + 1) as i8,
                        1,
                    ) else {
                        break;
                    };
                    let length = month.days_in_month();
                    let candidates = match &self.frequency {
                        Frequency::Monthly(Month::Days(days)) => days.clone(),
                        Frequency::Monthly(Month::Weekdays(days, ordinal)) => {
                            let start = month.weekday().to_sunday_zero_offset();
                            (1..=length)
                                .filter(|day| {
                                    days.contains(&((start + day - 1) % 7))
                                        && (*ordinal == 0
                                            || (*ordinal == -1 && day + 7 > length)
                                            || (day + 6) / 7 == *ordinal)
                                })
                                .collect()
                        }
                        _ => vec![seed.day().min(length)],
                    };
                    for number in candidates {
                        if number > length {
                            continue;
                        }
                        let day = day_offset(month, i32::from(number) - 1);
                        if day < seed {
                            continue;
                        }
                        if day > last || emitted >= count {
                            return result;
                        }
                        emitted += 1;
                        if day >= first {
                            result.push(day);
                        }
                    }
                }
            }
        }
        result
    }
}

pub(super) fn valid_event(event: &Value) -> bool {
    let Some(id) = event["id"].as_str() else {
        return false;
    };
    if Item::event(id, event, None).is_none() {
        return false;
    }
    let Some(rule) = event.get("recurrence") else {
        return event.get("exceptions").is_none();
    };
    Rule::parse(rule).is_some()
        && event.get("exceptions").is_none_or(|edits| {
            edits.as_object().is_some_and(|map| {
                map.iter().all(|(key, value)| {
                    day_key(key).is_some()
                        && (value.is_null() || Item::event(id, value, None).is_some())
                })
            })
        })
}

pub(super) fn first_start(event: &Value, tz: &TimeZone) -> Option<i64> {
    let start = event["start"].as_i64()?;
    let Some(value) = event.get("recurrence") else {
        return Some(start);
    };
    let rule = Rule::parse(value)?;
    let clock = date_time(tz, start)?;
    let seed = clock.date();
    let last = seed
        .checked_add(Span::new().days(rule.interval * 366 + 366))
        .unwrap_or(Date::MAX);
    let first = rule.scheduled(seed, seed, last).into_iter().next()?;
    if first == seed {
        Some(start)
    } else {
        local(tz, first, clock.time())
    }
}

pub(super) fn tag_sources<'a>(event: &'a Value, tz: &TimeZone) -> Vec<&'a Value> {
    let has_tags = |data: &Value| data["tags"].as_array().is_some_and(|tags| !tags.is_empty());
    let tagged = has_tags(event);
    let mut edits = event["exceptions"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, edit)| has_tags(edit))
        .peekable();
    if !tagged && edits.peek().is_none() {
        return Vec::new();
    }
    let Some(id) = event["id"].as_str() else {
        return Vec::new();
    };
    let Some(item) = Item::event(id, event, None) else {
        return Vec::new();
    };
    let mut sources = Vec::new();
    let Some(rule) = event.get("recurrence") else {
        sources.extend(tagged.then_some(event));
        return sources;
    };
    let Some(rule) = Rule::parse(rule) else {
        return Vec::new();
    };
    let Some(seed) = date_time(tz, item.start).map(|start| start.date()) else {
        return Vec::new();
    };
    sources.extend(tagged.then_some(event));
    sources.extend(edits.filter_map(|(key, edit)| {
        let day = day_key(key)?;
        Item::event(id, edit, Some(day))?;
        (!rule.scheduled(seed, day, day).is_empty()).then_some(edit)
    }));
    sources
}

pub(super) fn occurrences(events: &[Value], tz: &TimeZone, first: Date, to: Date) -> Vec<Item> {
    let range = midnight(tz, first)..midnight(tz, to);
    let mut result = Vec::new();
    if range.is_empty() {
        return result;
    }
    for event in events {
        let Some(id) = event["id"].as_str() else {
            continue;
        };
        let Some(item) = Item::event(id, event, None) else {
            continue;
        };
        let Some(rule) = event.get("recurrence") else {
            if item.overlaps(&range) {
                result.push(item);
            }
            continue;
        };
        let Some(rule) = Rule::parse(rule) else {
            continue;
        };
        let Some(start_clock) = date_time(tz, item.start) else {
            continue;
        };
        let Some(end_clock) = date_time(tz, item.end) else {
            continue;
        };
        let seed = start_clock.date();
        let span = distance(seed, end_clock.date());
        let edits = event["exceptions"].as_object();
        for day in rule.scheduled(seed, day_offset(first, -span - 1), day_offset(to, -1)) {
            if edits.is_some_and(|map| map.contains_key(&day.to_string())) {
                continue;
            }
            let mut occurrence = item.clone();
            if seed != day {
                let Some(start) = local(tz, day, start_clock.time()) else {
                    continue;
                };
                if date_time(tz, start).is_none_or(|dt| dt.date() != day) {
                    continue;
                }
                let wall_end = local(tz, day_offset(day, span), end_clock.time());
                occurrence.start = start;
                occurrence.end = wall_end
                    .filter(|t| *t > start)
                    .unwrap_or(start + item.end - item.start);
            }
            occurrence.instance = Some(day);
            if occurrence.overlaps(&range) {
                result.push(occurrence);
            }
        }
        if let Some(edits) = edits {
            for (key, edit) in edits {
                let Some(day) = day_key(key) else { continue };
                let Some(changed) = Item::event(id, edit, Some(day)) else {
                    continue;
                };
                if changed.overlaps(&range) && !rule.scheduled(seed, day, day).is_empty() {
                    result.push(changed);
                }
            }
        }
    }
    result
}
