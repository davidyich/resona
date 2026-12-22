// GFM has no column widths. Keep ordinary tables byte-for-byte unchanged.
// Only a manual resize writes a standalone, invisible Markdown comment.
pub(crate) const MIN_COLUMN: u16 = 72;
pub(crate) const MAX_COLUMN: u16 = 1200;

const PREFIX: &str = "<!-- resona-columns: ";

pub(super) fn read(source: &str, at: usize, count: usize) -> Option<(usize, Vec<u16>)> {
    let before = source[..at].strip_suffix('\n')?;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = before[start..].trim_end_matches('\r');
    let widths = line.strip_prefix(PREFIX)?.strip_suffix(" -->")?;
    if widths.len() > count.saturating_mul(5) {
        return None;
    }
    let values = widths
        .split(',')
        .map(|w| {
            w.parse::<u16>()
                .ok()
                .filter(|w| (MIN_COLUMN..=MAX_COLUMN).contains(w))
        })
        .collect::<Option<Vec<_>>>()?;
    (values.len() == count).then_some((start, values))
}

pub(super) fn write(widths: &[u16], eol: &str) -> String {
    if widths.is_empty() {
        return String::new();
    }
    let values = widths
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    format!("{PREFIX}{values} -->{eol}")
}
