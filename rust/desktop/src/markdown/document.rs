use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;
use url::Url;

pub(super) fn parser(source: &str) -> Parser<'_> {
    Parser::new_ext(
        source,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS,
    )
}

// Keep in sync with validWebLink in desktop/materials.ts. In particular,
// validating just the parsed URL loses tabs, newlines and backslashes.
pub(super) fn valid_web_link(value: &str) -> bool {
    (value
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        || value
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://")))
        && value.encode_utf16().count() <= 4096
        && !value
            .chars()
            .any(|c| c.is_whitespace() || c < ' ' || c == '\\' || c == '\u{feff}')
        && Url::parse(value).is_ok_and(|url| {
            url.has_host() && url.username().is_empty() && url.password().is_none()
        })
}

#[derive(Debug, Default, PartialEq, Clone, Copy)]
pub(super) struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
}

#[derive(Default, Debug, PartialEq)]
pub(super) struct Inline {
    pub text: String,
    pub spans: Vec<(Range<usize>, Marks)>,
    pub links: Vec<(Range<usize>, String)>,
}

impl Inline {
    fn push(&mut self, text: &str, marks: Marks) {
        let start = self.text.len();
        self.text.push_str(text);
        if marks != Marks::default() && !text.is_empty() {
            self.spans.push((start..self.text.len(), marks));
        }
    }
}

#[derive(Default, Debug, PartialEq)]
pub(super) enum Kind {
    #[default]
    Root,
    Paragraph,
    Heading(usize),
    Quote,
    Code,
    Rule,
    List(Option<u64>),
    Item,
    Table(Vec<Alignment>),
    Row,
    Cell,
}

#[derive(Default, Debug, PartialEq)]
pub(super) struct Block {
    pub kind: Kind,
    pub widths: Vec<u16>,
    pub offset: usize,
    pub inline: Inline,
    pub checked: Option<bool>,
    pub children: Vec<Block>,
}

pub(super) fn read(source: &str) -> Block {
    read_with_links(source, valid_web_link)
}

pub(super) fn read_with_links(source: &str, allowed: fn(&str) -> bool) -> Block {
    let mut parents = vec![];
    let mut current = Block::default();
    let mut stack = Vec::new();
    let mut marks = Marks::default();
    let mut link = None;
    for (event, range) in parser(source).into_offset_iter() {
        let offset = range.start;
        match event {
            Event::Start(tag) => {
                let kind = match tag {
                    Tag::Paragraph => Kind::Paragraph,
                    Tag::Heading { level, .. } => Kind::Heading(level as usize),
                    Tag::BlockQuote(_) => Kind::Quote,
                    Tag::CodeBlock(_) => Kind::Code,
                    Tag::List(start) => Kind::List(start),
                    Tag::Item => Kind::Item,
                    Tag::Table(align) => Kind::Table(align),
                    Tag::TableHead | Tag::TableRow => Kind::Row,
                    Tag::TableCell => Kind::Cell,
                    _ => {
                        stack.push(marks);
                        match tag {
                            Tag::Emphasis => marks.italic = true,
                            Tag::Strong => marks.bold = true,
                            Tag::Strikethrough => marks.strike = true,
                            Tag::Link { dest_url, .. } if allowed(&dest_url) => {
                                marks.link = true;
                                link = Some((current.inline.text.len(), dest_url.into_string()));
                            }
                            _ => (),
                        }
                        continue;
                    }
                };
                // Keep rendering bounded even on deeply nested imported text.
                if parents.len() >= 64 {
                    let mut literal = Block {
                        kind: Kind::Paragraph,
                        ..Default::default()
                    };
                    literal.inline.text = source.to_owned();
                    return literal;
                }
                let widths = match &kind {
                    Kind::Table(align) if parents.is_empty() => {
                        super::columns::read(source, offset, align.len()).map(|(_, values)| values)
                    }
                    _ => None,
                };
                parents.push(current);
                current = Block {
                    kind,
                    offset,
                    widths: widths.unwrap_or_default(),
                    ..Default::default()
                };
            }
            Event::End(tag) => match tag {
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::CodeBlock
                | TagEnd::List(_)
                | TagEnd::Item
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow
                | TagEnd::TableCell => {
                    if let Kind::Code = current.kind {
                        current.inline.text = current
                            .inline
                            .text
                            .strip_suffix('\n')
                            .unwrap_or(&current.inline.text)
                            .to_owned();
                    }
                    let mut parent = parents.pop().expect("unbalanced Markdown block");
                    parent.children.push(current);
                    current = parent;
                }
                _ => {
                    if tag == TagEnd::Link
                        && let Some((start, url)) = link.take()
                    {
                        current
                            .inline
                            .links
                            .push((start..current.inline.text.len(), url));
                    }
                    marks = stack.pop().unwrap_or_default();
                }
            },
            Event::Text(text) => current.inline.push(&text, marks),
            Event::Code(text) => current.inline.push(
                &text,
                Marks {
                    code: true,
                    ..marks
                },
            ),
            Event::SoftBreak | Event::HardBreak => current.inline.push("\n", marks),
            Event::Rule => current.children.push(Block {
                kind: Kind::Rule,
                offset,
                ..Default::default()
            }),
            Event::TaskListMarker(checked) => {
                if matches!(current.kind, Kind::Item) {
                    current.checked = Some(checked);
                } else if let Some(parent) = parents.last_mut() {
                    parent.checked = Some(checked);
                }
            }
            // skipHtml in ui/note-markdown.tsx. Image alt text arrives as text
            // events, so the preview never needs to load an external asset.
            _ => (),
        }
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_groups_tasks_quotes_cells_and_code_and_skips_html() {
        let doc = read(
            "## Пример\n\n- [x] **done**\n- [ ] *ещё*\n\n> ~~gone~~\n\n| Fruit | Count |\n| --- | ---: |\n| яблоко | `2` |\n\n<!-- invisible -->\n\n```rs\nlet a = 0;\n```",
        );
        let [title, list, quote, table, code] = doc.children.as_slice() else {
            panic!("{doc:#?}")
        };
        assert_eq!(title.kind, Kind::Heading(2));
        assert_eq!(title.inline.text, "Пример");
        assert_eq!(list.children[0].checked, Some(true));
        assert!(list.children[0].inline.spans[0].1.bold);
        assert_eq!(list.children[1].checked, Some(false));
        assert!(list.children[1].inline.spans[0].1.italic);
        assert!(quote.children[0].inline.spans[0].1.strike);
        assert_eq!(
            table.kind,
            Kind::Table(vec![Alignment::None, Alignment::Right])
        );
        assert_eq!(table.children[1].children[0].inline.text, "яблоко");
        assert!(table.children[1].children[1].inline.spans[0].1.code);
        assert_eq!(code.inline.text, "let a = 0;");
    }

    #[test]
    fn link_policy_preserves_the_path_and_never_opens_local_files_or_images() {
        let doc = read(
            "[Guide](https://example.test/Guide?A=b#top) [Local](file:///private.txt) ![alt](https://example.test/image)",
        );
        let inline = &doc.children[0].inline;
        assert_eq!(inline.text, "Guide Local alt");
        assert_eq!(
            inline.links,
            vec![(0..5, "https://example.test/Guide?A=b#top".into())]
        );
        for value in [
            "javascript:alert(0)",
            "//example.test",
            "https://u:p@example.test",
            "https://example.test/a\\b",
            "https://example.test/\n",
            "https://",
            "https://example.test/a b",
        ] {
            assert!(!valid_web_link(value), "{value}");
        }
        assert!(!valid_web_link(&format!(
            "https://example.test/{}",
            "🙂".repeat(2050)
        )));
    }
}
