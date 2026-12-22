use crate::style::Language;
use resona_library::objects::{CatalogType, type_label};
use std::collections::HashSet;

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct TypeFilter(HashSet<String>);

impl TypeFilter {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    // The creation form can preselect a type only when the filter specifies one.
    pub fn as_str(&self) -> &str {
        if self.0.len() == 1 {
            self.0.iter().next().unwrap()
        } else {
            ""
        }
    }

    pub fn selected(&self, key: &str) -> bool {
        if key.is_empty() {
            self.is_empty()
        } else {
            self.0.contains(key)
        }
    }

    pub fn includes(&self, key: &str) -> bool {
        self.is_empty() || self.0.contains(key)
    }

    pub fn toggle(&mut self, key: &str) {
        if key.is_empty() {
            self.clear();
        } else if !self.0.remove(key) {
            self.0.insert(key.to_owned());
        }
    }

    pub fn remap(&mut self, source: &str, target: Option<&str>) {
        if self.0.remove(source)
            && let Some(key) = target
        {
            self.0.insert(key.to_owned());
        }
    }

    pub fn prune(&mut self, catalog: &[CatalogType], show_tasks: bool) {
        self.0.retain(|key| {
            available(key, show_tasks) && catalog.iter().any(|item| item.key == *key)
        });
    }

    pub fn captions(&self, catalog: &[CatalogType], lang: Language) -> (String, String) {
        let names = catalog
            .iter()
            .filter(|item| self.0.contains(&item.key))
            .map(|item| label(item, lang))
            .collect::<Vec<_>>();
        match names.as_slice() {
            [] => {
                let all = lang.t("Все типы", "All types");
                (all.into(), all.into())
            }
            [name] => ((*name).into(), (*name).into()),
            _ => {
                let count = names.len();
                let noun = if lang == Language::Ru {
                    match (count % 10, count % 100) {
                        (1, n) if n != 11 => "тип",
                        (2..=4, n) if !(12..=14).contains(&n) => "типа",
                        _ => "типов",
                    }
                } else {
                    "types"
                };
                (format!("{count} {noun}"), names.join(", "))
            }
        }
    }
}

impl PartialEq<&str> for TypeFilter {
    fn eq(&self, key: &&str) -> bool {
        self.0.len() == 1 && self.0.contains(*key)
    }
}

pub(super) fn available(key: &str, show_tasks: bool) -> bool {
    key != "task" || show_tasks
}

pub(super) fn label(item: &CatalogType, lang: Language) -> &str {
    if item.key.starts_with("custom:") {
        &item.label
    } else {
        type_label(&item.key, lang == Language::Ru, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_missing_types_and_preserves_the_remaining_union() {
        let catalog = [
            ("person", "People"),
            ("project", "Projects"),
            ("task", "Tasks"),
        ]
        .map(|(key, name)| CatalogType {
            key: key.into(),
            label: name.into(),
            count: 0,
            pending: 0,
        });
        let mut filter = TypeFilter::default();
        for key in ["project", "custom:removed", "person", "task"] {
            filter.toggle(key);
        }
        filter.prune(&catalog, false);
        assert_eq!(
            filter.captions(&catalog, Language::Ru),
            ("2 типа".into(), "Люди, Проекты".into())
        );
        assert_eq!(
            filter.captions(&catalog, Language::En),
            ("2 types".into(), "People, Projects".into())
        );
        assert!(filter.includes("person") && filter.includes("project"));
        assert!(!filter.includes("custom:removed") && !filter.includes("task"));
        filter.toggle("project");
        assert_eq!(filter.as_str(), "person");
        filter.prune(&[], false);
        assert!(filter.selected("") && filter.includes("file"));
    }
}
