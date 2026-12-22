use crate::Resona;
use gpui::Context;
use url::Url;

fn external_url(value: &str) -> Option<Url> {
    let (scheme, _) = value.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || value.encode_utf16().count() > 4096
        || value
            .chars()
            .any(|c| c < ' ' || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    let url = Url::parse(value).ok()?;
    (url.has_host() && url.username().is_empty() && url.password().is_none()).then_some(url)
}

impl Resona {
    pub(crate) fn open_attachment_link(&mut self, value: &str, cx: &mut Context<Self>) {
        if let Some(url) = external_url(value)
            && !cfg!(test)
        {
            cx.open_url(url.as_str());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_credential_free_http_links_reach_the_system_browser() {
        for input in [
            "file:///etc/passwd",
            "data:text/html,test",
            "https:malformed",
            "https://user:pass@host.test",
            "https://host.test/ test",
            "http://host.test\\folder",
            "https://host.test/a\nb",
            "https://",
        ] {
            assert_eq!(external_url(input), None);
        }
        assert!(external_url(&format!("https://example.test/{}", "a".repeat(4096))).is_none());
        assert_eq!(
            external_url("HTTPS://ExAmple.test:443/A?q=1#Part")
                .unwrap()
                .as_str(),
            "https://example.test/A?q=1#Part"
        );
    }
}
