use std::{borrow::Cow, cell::RefCell, collections::HashMap};

const OUTLINE_HEADER: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" "#,
    r#"fill="none" stroke="currentColor" stroke-width=""#,
);
const OUTLINE_WEIGHT: &str = "1.875";

// Sparse marks need more coverage at 16 px. The closely spaced stems in
// paragraph, quote and table marks already carry enough ink.
const OPTICAL_WEIGHTS: &[(&str, &str)] = &[
    (include_str!("../editor/icons/Code.svg"), "2.125"),
    (include_str!("../editor/icons/List.svg"), "2.125"),
    (include_str!("../editor/icons/ListChecks.svg"), "2.125"),
    (include_str!("../editor/icons/Pilcrow.svg"), "1.75"),
    (include_str!("../editor/icons/Quote.svg"), "1.75"),
    (include_str!("../../art/BlockTable.svg"), "1.75"),
];

type IconCache = HashMap<(usize, usize), Cow<'static, [u8]>>;

thread_local! {
    static ICONS: RefCell<IconCache> = RefCell::default();
}

/// Prepare the same embedded icon for both GPUI's SVG element and canvas paint.
/// The SVG rewrite runs once per static asset on the drawing thread.
pub(crate) fn with_icon_svg<R>(bytes: &'static [u8], use_svg: impl FnOnce(&[u8]) -> R) -> R {
    ICONS.with_borrow_mut(|icons| {
        let data = icons
            .entry((bytes.as_ptr() as usize, bytes.len()))
            .or_insert_with(|| prepare(bytes));
        use_svg(data.as_ref())
    })
}

fn prepare(bytes: &'static [u8]) -> Cow<'static, [u8]> {
    // Keep the table centered and move its grid off pixel boundaries at 16 px
    // and 1× scale.
    let bytes = if bytes.trim_ascii_end()
        == include_bytes!("../editor/icons/Table2.svg").trim_ascii_end()
    {
        include_bytes!("../../art/BlockTable.svg").as_slice()
    } else {
        bytes
    };
    match apply_weight(bytes) {
        Some(data) => Cow::Owned(data),
        None => Cow::Borrowed(bytes),
    }
}

fn apply_weight(bytes: &'static [u8]) -> Option<Vec<u8>> {
    // Both shipped outline sources use this header, including the generated
    // object glyphs. Filled controls, brands and illustrations have other headers.
    let tail = std::str::from_utf8(bytes)
        .ok()?
        .strip_prefix(OUTLINE_HEADER)?;
    let (original, rest) = tail.split_once('"')?;

    let outline = rest.trim_ascii_end();
    let weight = OPTICAL_WEIGHTS
        .iter()
        .find_map(|&(reference, weight)| {
            let (_, reference) = reference.strip_prefix(OUTLINE_HEADER)?.split_once('"')?;
            (reference.trim_ascii_end() == outline).then_some(weight)
        })
        .unwrap_or(OUTLINE_WEIGHT);

    if original == weight {
        return None;
    }
    Some(format!("{OUTLINE_HEADER}{weight}\"{rest}").into_bytes())
}
