use crate::{proposal::creation_enabled, string};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

const LIMIT: usize = 24;
const OBJECTS: &[&str] = &["person", "project", "term", "fact", "custom"];

pub(super) struct Intent(Vec<Requested>);

struct Requested {
    kind: &'static str,
    min: usize,
    max: usize,
}

fn number(value: &str) -> Option<usize> {
    match value {
        "a" | "an" | "one" | "одну" | "один" => Some(1),
        "two" | "два" | "две" | "пару" | "пара" => Some(2),
        "three" | "три" => Some(3),
        "four" | "четыре" => Some(4),
        "five" | "пять" => Some(5),
        "six" | "шесть" => Some(6),
        "seven" | "семь" => Some(7),
        "eight" | "восемь" => Some(8),
        "nine" | "девять" => Some(9),
        "ten" | "десять" => Some(10),
        _ => value.parse().ok(),
    }
}

fn kind(noun: &str) -> (&'static str, bool) {
    match noun {
        "задачу" | "задача" | "task" => ("task", false),
        "задачи" | "задач" | "tasks" => ("task", true),
        "заметку" | "заметка" | "note" => ("note", false),
        "заметки" | "заметок" | "notes" => ("note", true),
        "встречу" | "встреча" | "meeting" => ("meeting", false),
        "встречи" | "встреч" | "meetings" => ("meeting", true),
        "проект" | "project" => ("project", false),
        "проекты" | "проектов" | "projects" => ("project", true),
        "термин" | "term" => ("term", false),
        "термины" | "терминов" | "terms" => ("term", true),
        "факт" | "fact" => ("fact", false),
        "факты" | "фактов" | "facts" => ("fact", true),
        "человека" | "контакт" | "person" | "contact" => ("person", false),
        "людей" | "контакты" | "контактов" | "people" | "contacts" => {
            ("person", true)
        }
        "объект" | "object" => ("object", false),
        _ => ("object", true),
    }
}

fn item_count(text: &str) -> Option<usize> {
    static ORDINAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:^|\s)(?:(?:и|and)\s+)?(?:(перв(?:ое|ая|ый)|втор(?:ое|ая|ой)|третье|третья|третий|четв[её]рт(?:ое|ая|ый)|пят(?:ое|ая|ый)|first|second|third|fourth|fifth)[ \t]*[—–:.-]|([0-9]{1,2})[.)][ \t]+)",
        )
        .unwrap()
    });
    static BULLET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^[ \t]*[-*•][ \t]+\S").unwrap());
    let mut count = 0;
    for item in ORDINAL.captures_iter(text) {
        let value = match item.get(1) {
            Some(word) => match word.as_str().to_lowercase().as_str() {
                "первое" | "первая" | "первый" | "first" => 1,
                "второе" | "вторая" | "второй" | "second" => 2,
                "третье" | "третья" | "третий" | "third" => 3,
                "четвертое" | "четвертая" | "четвертый" | "четвёртое" | "четвёртая"
                | "четвёртый" | "fourth" => 4,
                _ => 5,
            },
            None => item.get(2)?.as_str().parse().ok()?,
        };
        count += 1;
        if value != count {
            return None;
        }
    }
    if count < 2 {
        count = BULLET.find_iter(text).count();
    }
    (count >= 2).then_some(count)
}

impl Intent {
    pub(super) fn detect(question: &str) -> Option<Self> {
        static COMMAND: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)^\s*(?:(?:пожалуйста|please)[\s,]+)?(?:(?:ты|вы)\s+)?(?:создай(?:те)?|добавь(?:те)?|сделай(?:те)?|заведи(?:те)?|create|add|make)\b[\s,]+(?:(?:пожалуйста|please)[\s,]+)?").unwrap()
        });
        static KEEP_DRAFT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)\b(?:не\s+(?:создавай(?:те)?|создавать|сохраняй(?:те)?|сохранять|добавляй(?:те)?|добавлять|записывай(?:те)?|записывать)|(?:do\s+not|don['’]t|never)\s+(?:save|create|add|write|commit)|(?:только|лишь)\s+(?:черновик|предложи|покажи)|сначала\s+(?:покажи|предложи|согласуй)|(?:draft|review)\s+only|(?:show|review)\s+(?:me\s+)?(?:it\s+|them\s+)?first|после\s+(?:моего\s+)?(?:согласия|подтверждения))\b").unwrap()
        });
        static HEAD: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?ix)^\s*(?:(?:ровно|exactly)\s+)?(?:(?<quantity>\d{1,2}|a|an|one|two|three|four|five|six|seven|eight|nine|ten|some|several|multiple|две|два|три|четыре|пять|шесть|семь|восемь|девять|десять|одну|один|несколько|пару|пара|много)\s+)?(?:следующ(?:ую|ий|ие|их)\s+|(?:the\s+)?following\s+)?(?<noun>задачу|задача|задачи|задач|tasks?|заметку|заметка|заметки|заметок|notes?|встречу|встреча|встречи|встреч|meetings?|проект|проекты|проектов|projects?|термин|термины|терминов|terms?|факт|факты|фактов|facts?|человека|контакт|людей|контакты|контактов|person|people|contacts?|объект|объекты|объектов|objects?)\b").unwrap()
        });
        static NEXT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)^(?:\s+(?:и|and|или|or)\s+|\s*,\s*(?:(?:и|and|или|or)\s+)?)").unwrap()
        });
        static CHOICE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\b(?:или|or)\b").unwrap());
        let question = question.trim();
        if question.ends_with('?') || KEEP_DRAFT.is_match(question) {
            return None;
        }
        let mut rest = &question[COMMAND.find(question)?.end()..];
        let mut requested = Vec::new();
        loop {
            let Some(head) = HEAD.captures(rest) else {
                break;
            };
            let noun = head.name("noun")?.as_str().to_lowercase();
            let (kind, plural) = kind(&noun);
            let quantity = head.name("quantity").map(|m| m.as_str().to_lowercase());
            let explicit = quantity.as_deref().and_then(number);
            let min = explicit.unwrap_or(if plural { 2 } else { 1 });
            let max = explicit.unwrap_or(if plural { LIMIT } else { 1 });
            if min == 0 || max > LIMIT {
                return None;
            }
            requested.push(Requested { kind, min, max });
            rest = &rest[head.get(0)?.end()..];
            let Some(next) = NEXT.find(rest) else {
                break;
            };
            if CHOICE.is_match(next.as_str()) {
                return None;
            }
            let after = &rest[next.end()..];
            if !HEAD.is_match(after) {
                break;
            }
            rest = after;
        }
        if requested.len() == 1
            && let Some(count) = item_count(rest)
        {
            let group = &mut requested[0];
            if !(group.min..=group.max).contains(&count) {
                return None;
            }
            group.min = count;
            group.max = count;
        }
        (!requested.is_empty() && requested.iter().map(|r| r.min).sum::<usize>() <= LIMIT)
            .then_some(Self(requested))
    }

    pub(super) fn enabled(&self, settings: &Value) -> bool {
        self.0.iter().all(|r| {
            if r.kind == "object" {
                OBJECTS.iter().any(|kind| creation_enabled(settings, kind))
            } else {
                creation_enabled(settings, r.kind)
            }
        })
    }

    pub(super) fn requirements(&self) -> Value {
        Value::Array(
            self.0
                .iter()
                .map(|r| json!({"type":r.kind,"min":r.min,"max":r.max}))
                .collect(),
        )
    }

    pub(super) fn permits(&self, items: &[Value]) -> bool {
        if items.is_empty() || items.len() > LIMIT {
            return false;
        }
        // Check the list in request order. Keep all possible group boundaries
        // when consecutive groups authorize some of the same kinds.
        let mut positions = vec![0];
        for r in &self.0 {
            let mut next = Vec::new();
            for start in positions {
                for (i, item) in items[start..].iter().take(r.max).enumerate() {
                    let kind = string(&item["type"]);
                    if kind != r.kind && !(r.kind == "object" && OBJECTS.contains(&kind)) {
                        break;
                    }
                    if i + 1 >= r.min {
                        next.push(start + i + 1);
                    }
                }
            }
            next.sort_unstable();
            next.dedup();
            positions = next;
        }
        positions.contains(&items.len())
    }
}
