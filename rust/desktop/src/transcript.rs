use resona_library::Segment;
use std::ops::Range;

pub struct Paragraph {
    pub rows: Range<usize>,
    pub text: String,
    length: usize,
}

/// Collapse adjacent phrases only for display. A timestamp, a citation and a
/// saved transcript always refer to the unmodified timed segment array.
pub fn paragraphs(segments: &[Segment]) -> Vec<Paragraph> {
    let mut groups = Vec::<Paragraph>::new();
    for (row, line) in segments.iter().enumerate() {
        let length = line.text.encode_utf16().count();
        if let Some(last) = groups.last_mut() {
            let first = &segments[last.rows.start];
            let end = segments[row - 1].end;
            if first.channel == line.channel
                && first.extra.get("speaker") == line.extra.get("speaker")
                && !line.extra.get("turnStart").is_some_and(|v| v == true)
                && (0.0..=2500.).contains(&(line.start - end))
                && line.end - first.start <= 45000.
                && last.length + length <= 640
            {
                last.rows.end += 1;
                last.length += length + 1;
                last.text.push(' ');
                last.text.push_str(&line.text);
                continue;
            }
        }
        groups.push(Paragraph {
            rows: row..row + 1,
            text: line.text.clone(),
            length,
        });
    }
    groups
}

pub fn edit(segments: &mut [Segment], value: &str) {
    if value.trim().is_empty() || segments.is_empty() {
        return;
    }
    let words: Vec<_> = value.split_whitespace().collect();
    let before = segments
        .iter()
        .enumerate()
        .flat_map(|(i, line)| line.text.split_whitespace().map(move |word| (word, i)))
        .collect::<Vec<_>>();
    let left = before
        .iter()
        .zip(&words)
        .take_while(|((a, _), b)| a == *b)
        .count();
    if left == words.len() && left == before.len() {
        return;
    }
    let right = before[left..]
        .iter()
        .rev()
        .zip(words[left..].iter().rev())
        .take_while(|((a, _), b)| a == *b)
        .count();
    let removed = before.len() - left - right;
    let inserted = words.len() - left - right;
    let mut texts = vec![vec![]; segments.len()];
    for (i, word) in words.iter().enumerate() {
        let source = if i < left {
            i
        } else if i >= words.len() - right {
            i - inserted + removed
        } else {
            left + (i - left) * removed / inserted
        };
        let row = before
            .get(source)
            .or_else(|| before.last())
            .map_or(0, |(_, i)| *i);
        texts[row].push(*word);
    }
    for (segment, row) in segments.iter_mut().zip(texts) {
        segment.text = row.join(" ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines() -> Vec<Segment> {
        serde_json::from_value(json!([
            {"start":0,"end":300,"channel":"mic","speaker":"a","text":"old plan"},
            {"start":2800,"end":3300,"channel":"mic","speaker":"a","text":"for autumn"},
            {"start":3300,"end":3500,"channel":"mic","speaker":"a","turnStart":true,"text":"next"},
            {"start":3500,"end":3600,"channel":"mic","speaker":"b","text":"more"},
            {"start":3600,"end":3700,"channel":"system","speaker":"b","text":"last"}
        ]))
        .unwrap()
    }

    #[test]
    fn presentation_preserves_boundaries_and_original_indices() {
        let entries = lines();
        let grouped = paragraphs(&entries);
        assert_eq!(grouped.len(), 4);
        assert_eq!(grouped[0].rows, 0..2);
        assert_eq!(grouped[0].text, "old plan for autumn");
        assert_eq!(grouped[3].rows, 4..5);
    }

    #[test]
    fn redistribute_keeps_timestamps_evidence_and_unedited_words() {
        let mut entries = lines();
        edit(&mut entries[..2], "old new approach to autumn");
        assert_eq!(entries[0].text, "old new approach");
        assert_eq!(entries[1].text, "to autumn");
        edit(&mut entries[..2], "old");
        assert_eq!(entries[1].text, "");
        for (mut actual, expected) in entries.into_iter().zip(lines()) {
            actual.text = expected.text.clone();
            assert_eq!(actual, expected);
        }
    }
}
