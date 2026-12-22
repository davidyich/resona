//! Read the HTML representation on explicit paste. GPUI 0.3 supplies the
//! plain text independently, which is also the fallback on a read failure.

#[cfg(any(windows, target_os = "macos", test))]
const MAX_HTML: usize = 8 * 1024 * 1024;

#[cfg(windows)]
pub fn clipboard_html() -> Option<String> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    use windows_sys::core::w;

    struct Clipboard;
    impl Drop for Clipboard {
        fn drop(&mut self) {
            // SAFETY: this guard exists only after a successful OpenClipboard.
            unsafe { CloseClipboard() };
        }
    }

    // SAFETY: HTML Format is a registered HGLOBAL format. The system owns
    // the handle. Copy its contents while locked and before closing the
    // clipboard; no pointer escapes, and no clipboard ownership is changed.
    unsafe {
        let format = RegisterClipboardFormatW(w!("HTML Format"));
        if format == 0
            || IsClipboardFormatAvailable(format) == 0
            || OpenClipboard(std::ptr::null_mut()) == 0
        {
            return None;
        }
        let _clipboard = Clipboard;
        let handle = GetClipboardData(format);
        if handle.is_null() {
            return None;
        }
        let size = GlobalSize(handle);
        if !(1..=MAX_HTML).contains(&size) {
            return None;
        }
        let ptr = GlobalLock(handle).cast::<u8>();
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size);
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(size);
        let copy = bytes[..end].to_vec();
        GlobalUnlock(handle);
        drop(_clipboard);
        cf_html(&copy).map(str::to_owned)
    }
}

#[cfg(target_os = "macos")]
pub fn clipboard_html() -> Option<String> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML};
    // SAFETY: AppKit provides this immutable, process-lifetime type constant.
    let text = NSPasteboard::generalPasteboard()
        .stringForType(unsafe { NSPasteboardTypeHTML })?
        .to_string();
    (!text.trim().is_empty() && text.len() <= MAX_HTML).then_some(text)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn clipboard_html() -> Option<String> {
    None
}

#[cfg(any(windows, test))]
fn cf_html(bytes: &[u8]) -> Option<&str> {
    if bytes.len() > MAX_HTML {
        return None;
    }
    let first_tag = bytes.iter().position(|&b| b == b'<')?;
    let header = std::str::from_utf8(&bytes[..first_tag]).ok()?;
    let field = |key: &str| {
        header
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find_map(|(name, value)| name.trim().eq_ignore_ascii_case(key).then(|| value.trim()))
    };
    // CF_HTML offsets refer to UTF-8 bytes from the very start of the header.
    // Invalid declared ranges must never expose unselected cells in context.
    let range = |a: &str, b: &str| -> Option<&str> {
        let start = a.parse::<usize>().ok()?;
        let end = b.parse::<usize>().ok()?;
        if start < first_tag || start >= end {
            return None;
        }
        std::str::from_utf8(bytes.get(start..end)?).ok()
    };
    let fragment = match (field("StartFragment"), field("EndFragment")) {
        (None, None) | (Some("-1"), Some("-1")) => {
            let context = match (field("StartHTML"), field("EndHTML")) {
                (Some(a), Some(b)) if a != "-1" && b != "-1" => range(a, b)?,
                (None, None) | (Some("-1"), Some("-1")) => {
                    std::str::from_utf8(&bytes[first_tag..]).ok()?
                }
                _ => return None,
            };
            if let Some((_, rest)) = context.split_once("<!--StartFragment-->") {
                rest.split_once("<!--EndFragment-->")?.0
            } else if field("StartHTML").is_some() && !context.contains("<!--EndFragment-->") {
                context
            } else {
                return None;
            }
        }
        (Some(a), Some(b)) => range(a, b)?,
        _ => return None,
    };
    (!fragment.trim().is_empty()).then_some(fragment)
}

#[cfg(test)]
mod tests {
    use super::cf_html;

    #[test]
    fn cf_html_uses_fragment_bytes_and_rejects_bad_offsets() {
        let prefix = "<html>Ещё 🌷<table><!--StartFragment-->";
        let fragment = "<tr><td>мир</td></tr>";
        let suffix = "<!--EndFragment--></table></html>";
        let packet = |start, end| {
            format!(
                "Version:1.0\r\nStartHTML:-1\r\nEndHTML:-1\r\nStartFragment:{start:010}\r\nEndFragment:{end:010}\r\n{prefix}{fragment}{suffix}"
            )
        };
        let start = packet(0, 0).find(fragment).unwrap();
        let end = start + fragment.len();
        assert_eq!(cf_html(packet(start, end).as_bytes()), Some(fragment));
        for bad in [
            packet(0, end),
            packet(end, start),
            packet(start, 99999),
            packet(start, start + "<tr><td>".len() + 1),
        ] {
            assert_eq!(cf_html(bad.as_bytes()), None);
        }
        assert_eq!(
            cf_html(format!("{prefix}{fragment}{suffix}").as_bytes()),
            Some(fragment)
        );
        assert_eq!(cf_html(prefix.as_bytes()), None);
        assert_eq!(cf_html(b"text/plain only"), None);
        assert_eq!(cf_html(b"<table>unframed</table>"), None);
    }
}
