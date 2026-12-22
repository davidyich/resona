use regex::Regex;
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};

const TOKEN: &str = r"\p{L}\p{M}\p{N}\p{Pc}";
const JOINER: &str = r"'’\p{Pd}";

pub struct Dictionary {
    aliases: HashMap<String, String>,
    pattern: Regex,
}

fn fold(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn phrase(value: &Value) -> Option<&str> {
    let s = value.as_str()?;
    (s.encode_utf16().count() <= 120
        && s.chars().any(char::is_alphanumeric)
        && !s.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
    .then_some(s)
}

fn joined(mut adjacent: impl Iterator<Item = char>) -> bool {
    static WORD_CHAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!("[{TOKEN}]")).expect("Unicode token"));
    static JOIN_CHAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!("[{JOINER}]")).expect("Unicode joiner"));
    let Some(c) = adjacent.next() else {
        return false;
    };
    let mut buf = [0; 4];
    WORD_CHAR.is_match(c.encode_utf8(&mut buf))
        || JOIN_CHAR.is_match(c.encode_utf8(&mut buf))
            && adjacent
                .next()
                .is_some_and(|next| WORD_CHAR.is_match(next.encode_utf8(&mut buf)))
}

impl Dictionary {
    pub fn parse(value: &Value) -> Option<Self> {
        let items = value.as_array()?;
        if items.len() > 300 || items.is_empty() {
            return None;
        }
        let mut aliases = HashMap::new();
        let mut keys = vec![];
        for item in items {
            let term = phrase(&item["term"])?.trim();
            let variants = item["aliases"].as_array()?;
            if !(1..=20).contains(&variants.len()) {
                return None;
            }
            for alias in variants {
                let key = fold(phrase(alias)?);
                if aliases.insert(key.clone(), term.to_owned()).is_some() {
                    return None;
                }
                keys.push(key);
            }
        }
        keys.sort_by_cached_key(|key| std::cmp::Reverse(key.encode_utf16().count()));
        let choices = keys
            .into_iter()
            .map(|k| regex::escape(&k).replace(' ', r"[^\S\r\n\u2028\u2029]+"))
            .collect::<Vec<_>>()
            .join("|");
        // Check the right boundary in the pattern so an invalid long
        // alternative can fall back to a shorter one at the same position.
        let pattern = Regex::new(&format!(
            r"(?i:({choices}))(?:\z|[^{TOKEN}{JOINER}]|[{JOINER}](?:\z|[^{TOKEN}]))"
        ))
        .ok()?;
        Some(Self { aliases, pattern })
    }

    pub fn replace(&self, source: &str) -> String {
        let mut result = String::new();
        let mut offset = 0;
        let mut search_from = 0;
        while let Some(alias) = self
            .pattern
            .captures_at(source, search_from)
            .and_then(|captures| captures.get(1))
        {
            if joined(source[..alias.start()].chars().rev()) {
                // A failed left boundary can hide a valid alias inside this match.
                search_from = alias.start() + alias.as_str().chars().next().unwrap().len_utf8();
                continue;
            }
            search_from = alias.end();
            if let Some(term) = self.aliases.get(&fold(alias.as_str())) {
                result.push_str(&source[offset..alias.start()]);
                result.push_str(term);
                offset = alias.end();
            }
        }
        result.push_str(&source[offset..]);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn longest_alias_once_outside_compounds() {
        let dict = Dictionary::parse(&json!([
            {"term":"GitHub","aliases":["гит хаб","гитхаб"]},
            {"term":"GH","aliases":["github"]},
            {"term":"GitHub Actions","aliases":["гит хаб экшнс"]}
        ]))
        .unwrap();
        assert_eq!(
            dict.replace("«ГИТХАБ», гит\u{a0} хаб экшнс, GitHub, гитхаб-тест, гит\nхаб, GitHub’s"),
            "«GitHub», GitHub Actions, GH, гитхаб-тест, гит\nхаб, GitHub’s"
        );
        assert!(Dictionary::parse(&json!([{"term":"A","aliases":["x y","X  Y"]}])).is_none());
    }

    #[test]
    fn invalid_long_alias_does_not_hide_valid_shorter_or_overlapping_aliases() {
        let dict = Dictionary::parse(&json!([
            {"term":"GitHub","aliases":["гит хаб"]},
            {"term":"Git","aliases":["гит"]},
            {"term":"Hub","aliases":["хаб"]}
        ]))
        .unwrap();
        assert_eq!(
            dict.replace("гит хаб2; псевдогит хаб; псевдо-гит хаб; гит хаб"),
            "Git хаб2; псевдогит Hub; псевдо-гит Hub; GitHub"
        );
        assert_eq!(
            dict.replace("«гит», «хаб»; гит-хаб, гит’хаб, гит_хаб, гит\u{301} хаб"),
            "«Git», «Hub»; гит-хаб, гит’хаб, гит_хаб, гит\u{301} Hub"
        );
    }
}
