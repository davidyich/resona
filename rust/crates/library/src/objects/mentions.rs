//! Object descriptions use CommonMark. Recording notes stay plain UTF-8 on
//! disk and their marks address UTF-16 code units, as in the B2 renderer.
use crate::Entry;
use pulldown_cmark::{Event, LinkType, Parser, Tag, TagEnd};
use serde_json::Value;
use std::{collections::HashSet, ops::Range};

const OBJECT: &str = "#resona-object-";
const ENTRY: &str = "#resona-entry-";

struct Mention {
    id: String,
    link: Range<usize>,
    label: Range<usize>,
}

fn mentions(text: &str) -> Vec<Mention> {
    if !text.contains(OBJECT) {
        return vec![];
    }
    let mut result = Vec::new();
    let mut events = Parser::new(text).into_offset_iter();
    let mut image_depth = 0;
    while let Some((event, link)) = events.next() {
        match event {
            Event::Start(Tag::Image { .. }) => image_depth += 1,
            Event::End(TagEnd::Image) => image_depth -= 1,
            Event::Start(Tag::Link {
                dest_url,
                link_type,
                ..
            }) if image_depth == 0 => {
                let Some(id) = dest_url.strip_prefix(OBJECT) else {
                    continue;
                };
                let mut label = None::<Range<usize>>;
                for (event, span) in events.by_ref() {
                    if event == Event::End(TagEnd::Link) {
                        break;
                    }
                    match &mut label {
                        Some(range) => range.end = span.end,
                        None => label = Some(span),
                    }
                }
                if let Some(mut label) = label {
                    // Offset events can skip the initial escape and stop before the
                    // empty suffix on a collapsed reference, e.g. [\@Name][].
                    label.start = link.start + 1;
                    let mut link = link;
                    if link_type == LinkType::Collapsed
                        && text[link.end..].starts_with("[]")
                        && link.end == label.end + 1
                    {
                        link.end += 2;
                    }
                    result.push(Mention {
                        id: id.into(),
                        link,
                        label,
                    });
                }
            }
            _ => {}
        }
    }
    result
}

pub fn object_mention_ids(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    mentions(text)
        .into_iter()
        .map(|m| m.id)
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

pub(super) fn unlink_where(text: &str, mut removed: impl FnMut(&str) -> bool) -> Option<String> {
    let mut out = String::new();
    let mut start = 0;
    for m in mentions(text) {
        if removed(&m.id) {
            out.push_str(&text[start..m.link.start]);
            let label = &text[m.label];
            out.push_str(label.strip_prefix('@').unwrap_or(label));
            start = m.link.end;
        }
    }
    if start == 0 {
        return None;
    }
    out.push_str(&text[start..]);
    Some(out)
}

pub fn unlink_object_mentions(text: &str, ids: &HashSet<String>) -> String {
    unlink_where(text, |id| ids.contains(id)).unwrap_or_else(|| text.into())
}

fn coordinate(v: &Value) -> Option<usize> {
    v.as_f64()
        .filter(|n| n.fract() == 0. && *n >= 0.)
        .map(|n| n as usize)
}

pub fn valid_recording_mentions(text: &str, mentions: &Value) -> bool {
    let Some(marks) = mentions.as_array() else {
        return false;
    };
    if marks.is_empty() {
        return true;
    }
    let units = text.encode_utf16().collect::<Vec<_>>();
    let mut end = 0;
    marks.iter().all(|m| {
        let (Some(from), Some(to), Some(href)) = (
            coordinate(&m["from"]),
            coordinate(&m["to"]),
            m["href"].as_str(),
        ) else {
            return false;
        };
        let Some(id) = href
            .strip_prefix(OBJECT)
            .or_else(|| href.strip_prefix(ENTRY))
        else {
            return false;
        };
        if from < end
            || from >= to
            || to > units.len()
            || id.is_empty()
            || id.chars().any(crate::topic::js_space)
            || units[from..to].iter().any(|&u| matches!(u, 10 | 13))
        {
            return false;
        }
        end = to;
        true
    })
}

// Entry validation has already checked ranges. Removing only ASCII '@' cannot
// split a surrogate pair, even next to an emoji at the start of the label.
pub(super) fn detach_recording(
    entry: &Entry,
    deleted: &HashSet<String>,
) -> Option<(String, Value)> {
    let text = entry.recording_notes.as_deref()?;
    let marks = entry.extra.get("recordingMentions")?.as_array()?;
    if deleted.is_empty()
        || !marks.iter().any(|m| {
            m["href"]
                .as_str()
                .and_then(|s| s.strip_prefix(OBJECT))
                .is_some_and(|id| deleted.contains(id))
        })
    {
        return None;
    }
    let units = text.encode_utf16().collect::<Vec<_>>();
    let mut result = Vec::with_capacity(units.len());
    let mut remaining = Vec::new();
    let (mut offset, mut start) = (0, 0);
    for mark in marks {
        let from = coordinate(&mark["from"])?;
        let to = coordinate(&mark["to"])?;
        let href = mark["href"].as_str()?;
        if href
            .strip_prefix(OBJECT)
            .is_some_and(|id| deleted.contains(id))
        {
            if units.get(from) == Some(&(b'@' as u16)) {
                result.extend_from_slice(&units[start..from]);
                start = from + 1;
                offset += 1;
            }
        } else {
            let mut next = mark.clone();
            next["from"] = (from - offset).into();
            next["to"] = (to - offset).into();
            remaining.push(next);
        }
    }
    result.extend_from_slice(&units[start..]);
    Some((String::from_utf16(&result).ok()?, Value::Array(remaining)))
}
