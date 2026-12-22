use super::{TypeFilter, extra, list};
use resona_library::{
    Library,
    objects::{
        CatalogType, DraftIndex, Group, Occurrence, draft_index, topic_type_key, type_catalog,
    },
};
use serde_json::Value;
use std::{
    cell::{Ref, RefCell},
    collections::HashMap,
    path::PathBuf,
};

struct Revision<T> {
    root: PathBuf,
    revision: u64,
    value: T,
}

impl<T> Revision<T> {
    fn new(lib: &Library, value: T) -> Self {
        Self {
            root: lib.root().to_owned(),
            revision: lib.revision(),
            value,
        }
    }

    fn current(&self, lib: &Library) -> bool {
        self.revision == lib.revision() && self.root.as_path() == lib.root()
    }
}

fn read<'a, T>(
    slot: &'a RefCell<Option<Revision<T>>>,
    lib: &Library,
    current: impl FnOnce(&T) -> bool,
    load: impl FnOnce() -> T,
) -> Ref<'a, T> {
    if !slot
        .borrow()
        .as_ref()
        .is_some_and(|entry| entry.current(lib) && current(&entry.value))
    {
        slot.replace(Some(Revision::new(lib, load())));
    }
    Ref::map(slot.borrow(), |entry| &entry.as_ref().unwrap().value)
}

#[derive(Default)]
pub(super) struct Cache {
    catalog: RefCell<Option<Revision<Vec<CatalogType>>>>,
    index: RefCell<Option<Revision<Index>>>,
}

impl Cache {
    pub(super) fn catalog(&self, lib: &Library) -> Ref<'_, Vec<CatalogType>> {
        read(&self.catalog, lib, |_| true, || type_catalog(lib))
    }

    pub(super) fn index(&self, lib: &Library) -> Ref<'_, Index> {
        read(
            &self.index,
            lib,
            |_| true,
            || Index::new(draft_index(lib, None), true),
        )
    }
}

// Keep coordinates into the current revision, without owning transcripts or
// holding references across library mutations.
struct Location {
    entry: String,
    offset: usize,
    when: f64,
    reference: bool,
}

impl Location {
    fn new(item: Occurrence<'_>) -> Self {
        let offset = if let Some(link) = item.link {
            list(extra(item.entry, "objectLinks"))
                .iter()
                .position(|value| std::ptr::eq(value, link))
        } else {
            item.entry
                .objects
                .iter()
                .position(|value| std::ptr::eq(value, item.topic))
                // draft_index substitutes only the description and outgoing links.
                .or_else(|| {
                    item.entry
                        .objects
                        .iter()
                        .position(|value| value["id"] == item.topic["id"])
                })
        }
        .expect("an indexed occurrence belongs to its entry");
        Self {
            entry: item.entry.id.clone(),
            offset,
            when: item.when,
            reference: item.reference,
        }
    }

    fn resolve<'a>(&self, lib: &'a Library, primary: Option<&'a Value>) -> Option<Occurrence<'a>> {
        let entry = lib.get(&self.entry)?;
        let (topic, link) = if self.reference {
            (
                primary?,
                Some(list(extra(entry, "objectLinks")).get(self.offset)?),
            )
        } else {
            (entry.objects.get(self.offset)?, None)
        };
        Some(Occurrence {
            entry,
            topic,
            when: self.when,
            reference: self.reference,
            link,
        })
    }
}

struct CachedGroup {
    key: String,
    kind: String,
    primary: Location,
    occurrences: Vec<Location>,
    links: Vec<String>,
}

pub(super) struct GraphGroup<'a> {
    pub key: &'a str,
    pub kind: &'a str,
    pub primary: Occurrence<'a>,
    pub links: &'a [String],
}

pub(super) struct Index {
    groups: Vec<CachedGroup>,
    by_id: HashMap<String, String>,
    by_key: HashMap<String, usize>,
    timeline: Vec<(usize, usize)>,
}

impl Index {
    fn new(index: DraftIndex<'_>, timeline: bool) -> Self {
        let mut rows = Vec::new();
        let mut by_key = HashMap::new();
        let groups = index
            .groups
            .into_iter()
            .enumerate()
            .map(|(i, group)| {
                let occurrences: Vec<_> =
                    group.occurrences.into_iter().map(Location::new).collect();
                by_key.insert(group.key.clone(), i);
                CachedGroup {
                    key: group.key,
                    kind: topic_type_key(group.primary.topic),
                    primary: Location::new(group.primary),
                    occurrences,
                    links: group.links,
                }
            })
            .collect::<Vec<_>>();
        if timeline {
            for (group, item) in groups.iter().enumerate() {
                rows.extend(
                    item.occurrences
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| !item.reference)
                        .map(|(occurrence, _)| (group, occurrence)),
                );
            }
            rows.sort_by(|&(a, i), &(b, j)| {
                groups[b].occurrences[j]
                    .when
                    .total_cmp(&groups[a].occurrences[i].when)
            });
        }
        Self {
            groups,
            by_id: index
                .by_id
                .into_iter()
                .map(|(id, key)| (id.to_owned(), key))
                .collect(),
            by_key,
            timeline: rows,
        }
    }

    pub(super) fn key(&self, id: &str) -> Option<&str> {
        self.by_id.get(id).map(String::as_str)
    }

    pub(super) fn group<'a>(&self, lib: &'a Library, key: &str) -> Option<Group<'a>> {
        let group = self.groups.get(*self.by_key.get(key)?)?;
        let primary = group.primary.resolve(lib, None)?;
        Some(Group {
            key: group.key.clone(),
            primary,
            occurrences: group
                .occurrences
                .iter()
                .filter_map(|item| item.resolve(lib, Some(primary.topic)))
                .collect(),
            links: group.links.clone(),
        })
    }

    pub(super) fn primary<'a>(&self, lib: &'a Library, key: &str) -> Option<Occurrence<'a>> {
        self.groups
            .get(*self.by_key.get(key)?)?
            .primary
            .resolve(lib, None)
    }

    pub(super) fn candidates<'a>(&'a self, lib: &'a Library) -> impl Iterator<Item = &'a Value> {
        self.groups
            .iter()
            .filter_map(move |group| Some(group.primary.resolve(lib, None)?.topic))
    }

    pub(super) fn populated(&self) -> bool {
        !self.timeline.is_empty()
    }

    pub(super) fn graph_groups<'a>(
        &'a self,
        lib: &'a Library,
        kinds: &'a TypeFilter,
    ) -> impl Iterator<Item = GraphGroup<'a>> {
        self.groups
            .iter()
            .filter(move |group| kinds.includes(&group.kind))
            .filter_map(move |group| {
                Some(GraphGroup {
                    key: &group.key,
                    kind: &group.kind,
                    primary: group.primary.resolve(lib, None)?,
                    links: &group.links,
                })
            })
    }

    pub(super) fn timeline<'a>(
        &'a self,
        lib: &'a Library,
        kinds: &'a TypeFilter,
    ) -> impl Iterator<Item = Occurrence<'a>> {
        self.timeline
            .iter()
            .filter_map(move |&(group, occurrence)| {
                let group = &self.groups[group];
                kinds
                    .includes(&group.kind)
                    .then(|| &group.occurrences[occurrence])
                    .and_then(|item| item.resolve(lib, None))
            })
    }
}

#[derive(Default)]
pub(super) struct Draft(RefCell<Option<Revision<DraftData>>>);

struct DraftData {
    mentions: Vec<String>,
    related: Vec<String>,
    index: Index,
}

impl Draft {
    pub(super) fn index<'draft>(
        &self,
        lib: &Library,
        mentions: &[String],
        related: &[String],
        draft: impl FnOnce() -> (&'draft str, Value),
    ) -> Ref<'_, Index> {
        Ref::map(
            read(
                &self.0,
                lib,
                |data| data.mentions.as_slice() == mentions && data.related.as_slice() == related,
                || {
                    let (entry, topic) = draft();
                    DraftData {
                        mentions: mentions.to_vec(),
                        related: related.to_vec(),
                        index: Index::new(draft_index(lib, Some((entry, &topic))), false),
                    }
                },
            ),
            |data| &data.index,
        )
    }
}

impl crate::Resona {
    pub(crate) fn task_projects(&self) -> Vec<(String, String)> {
        let lib = &self.profile.library;
        let index = self.objects.cache.index(lib);
        index
            .graph_groups(lib, &TypeFilter::default())
            .filter(|group| group.kind == "project")
            .filter_map(|group| {
                Some((
                    group.key.to_owned(),
                    group.primary.topic["title"].as_str()?.to_owned(),
                ))
            })
            .collect()
    }

    pub(crate) fn task_project_members(&self, project: &str) -> std::collections::HashSet<String> {
        if project.is_empty() {
            return Default::default();
        }
        let lib = &self.profile.library;
        let index = self.objects.cache.index(lib);
        index
            .graph_groups(lib, &TypeFilter::default())
            .filter(|group| group.links.iter().any(|key| key == project))
            .map(|group| group.key.to_owned())
            .collect()
    }

    pub(crate) fn task_assignee_name<'a>(&'a self, task: &'a Value) -> Option<&'a str> {
        let stored = task["assignee"].as_str().filter(|name| !name.is_empty());
        let Some(id) = task["assigneeId"].as_str() else {
            return stored;
        };
        let lib = &self.profile.library;
        if lib.settings()["showObjects"] != true {
            return stored;
        }
        let index = self.objects.cache.index(lib);
        let Some(group) = index.key(id).and_then(|key| index.group(lib, key)) else {
            return stored;
        };
        group
            .occurrences
            .into_iter()
            .find(|o| !o.reference && o.id() == id && o.topic["type"] == "person")
            .and_then(|o| o.topic["title"].as_str())
            .or(stored)
    }
}
