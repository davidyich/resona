use super::{Item, Kind, TimeZone, lanes, occurrences, recurrence};
use recurrence::{first_start, valid_event};
use serde_json::{Value, json};

#[test]
fn spaces_follow_the_original_instance_when_a_repeat_moves_or_clears_its_tags() {
    use super::spaces::event_tags;
    use jiff::civil::date;
    let event = json!({
        "id":"class", "title":"Lesson", "start":3600000, "end":7200000,
        "tags":["Home", "＃home", "Kids"],
        "recurrence":{"frequency":"daily","interval":1,"end":{"type":"count","count":4}},
        "exceptions":{
            "1970-01-02":{"title":"Moved", "start":270000000, "end":273600000, "tags":["School"]},
            "1970-01-03":{"title":"Cleared", "start":176400000, "end":180000000, "tags":[]},
            "1970-01-04":{"title":"Inherited", "start":262800000, "end":266400000},
            "1970-01-08":{"title":"Out of series", "start":608400000, "end":612000000, "tags":["Old"]}
        }
    });
    let tz = TimeZone::UTC;
    let rows = occurrences(
        std::slice::from_ref(&event),
        &tz,
        date(1970, 1, 1),
        date(1970, 1, 9),
    );
    let tags = |title| {
        event_tags(
            &event,
            rows.iter().find(|r| r.title == title).unwrap().instance,
        )
    };
    assert_eq!(rows.len(), 4);
    assert_eq!(tags("Lesson"), ["Home", "Kids"]);
    assert_eq!(tags("Moved"), ["School"]);
    assert_eq!(tags("Inherited"), ["Home", "Kids"]);
    assert!(tags("Cleared").is_empty());
    assert_eq!(recurrence::tag_sources(&event, &tz).len(), 2);
}

#[test]
fn occurrences_and_columns_match_beta16() {
    let data: Value = serde_json::from_str(include_str!("reference.json")).unwrap();
    for (index, case) in data["cases"].as_array().unwrap().iter().enumerate() {
        let tz = TimeZone::get(case["zone"].as_str().unwrap()).unwrap();
        let event = &case["event"];
        assert_eq!(json!(valid_event(event)), case["valid"], "case {index}");
        if case["valid"] == false {
            continue;
        }
        assert_eq!(
            json!(first_start(event, &tz)),
            case["first"],
            "first in case {index}"
        );
        let from = case["from"].as_str().unwrap().parse().unwrap();
        let to = case["to"].as_str().unwrap().parse().unwrap();
        let items = occurrences(std::slice::from_ref(event), &tz, from, to);
        let actual = items
            .iter()
            .map(|item| {
                json!([
                    item.start,
                    item.end,
                    item.title,
                    item.instance.map(|day| day.to_string())
                ])
            })
            .collect::<Vec<_>>();
        assert_eq!(Value::Array(actual), case["occurrences"], "case {index}");
    }
    let slots = data["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pair| Item {
            id: String::new(),
            kind: Kind::Meeting,
            title: String::new(),
            instance: None,
            start: pair[0].as_i64().unwrap(),
            end: pair[1].as_i64().unwrap(),
        })
        .collect::<Vec<_>>();
    let result = lanes(&slots, 0..1440)
        .into_iter()
        .map(|l| json!([l.start, l.end, l.index, l.columns]))
        .collect::<Vec<_>>();
    assert_eq!(Value::Array(result), data["lanes"]);
}
