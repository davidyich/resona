use super::{Item, Kind, TimeZone, lanes, occurrences, recurrence};

#[test]
fn narrow_week_keeps_event_titles_when_recordings_overlap() {
    let item = |kind, start, end| Item {
        id: String::new(),
        kind,
        title: "Sprint planning".into(),
        start,
        end,
        instance: None,
    };
    for (start, end) in [(0, 85), (12, 35), (15, 85), (0, 60)] {
        let pair = [item(Kind::Meeting, start, end), item(Kind::Event, 0, 60)];
        let week = lanes(&pair, 0..1440, Some(82.));
        let event = week.iter().find(|l| l.item.kind == Kind::Event).unwrap();
        let recording = week.iter().find(|l| l.item.kind == Kind::Meeting).unwrap();
        assert_eq!(event.left, 0.);
        assert!(event.width * 82. >= 55.);
        assert!(recording.left >= event.width && recording.width * 82. >= 25.);
        assert_eq!((recording.start, recording.end), (start, end));
        for width in [None, Some(220.)] {
            assert!(lanes(&pair, 0..1440, width).iter().all(|l| l.width == 0.5));
        }
    }
    let chain = [
        item(Kind::Event, 0, 30),
        item(Kind::Meeting, 10, 50),
        item(Kind::Event, 30, 45),
        item(Kind::Meeting, 50, 80),
    ];
    let week = lanes(&chain, 0..1440, Some(82.));
    assert_eq!(week[0].left, week[2].left);
    assert_eq!(week[0].width, week[2].width);
    assert_eq!(week[3].width, 1.);
}
use recurrence::{first_start, valid_event};
use serde_json::{Value, json};

#[test]
fn recording_uses_the_active_occurrence_including_edits_and_overnight_repeats() {
    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 24 * HOUR;
    let events = [
        json!({
            "id":"night", "title":"Handover", "start":23 * HOUR, "end":DAY + HOUR,
            "recurrence":{"frequency":"daily","interval":1,"end":{"type":"count","count":4}},
            "exceptions":{
                "1970-01-03":null,
                "1970-01-04":{"title":"Rescheduled","start":4 * DAY + HOUR, "end":4 * DAY + 2 * HOUR}
            }
        }),
        json!({"id":"block","title":"Focus time","start":2 * DAY,"end":2 * DAY + HOUR}),
        json!({"id":"review","title":"Review","start":2 * DAY,"end":2 * DAY + HOUR / 2}),
    ];
    let title = |at| super::active_event_title(&events, &TimeZone::UTC, at);
    assert_eq!(title(23 * HOUR - 1), None);
    assert_eq!(title(23 * HOUR).as_deref(), Some("Handover"));
    assert_eq!(title(DAY + 1).as_deref(), Some("Handover"));
    assert_eq!(title(DAY + HOUR), None);
    assert_eq!(title(2 * DAY - 1).as_deref(), Some("Handover"));
    assert_eq!(title(2 * DAY).as_deref(), Some("Review"));
    assert_eq!(title(2 * DAY + HOUR / 2).as_deref(), Some("Focus time"));
    assert_eq!(title(3 * DAY), None);
    assert_eq!(title(4 * DAY), None);
    assert_eq!(title(4 * DAY + HOUR).as_deref(), Some("Rescheduled"));
}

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
    let result = lanes(&slots, 0..1440, None)
        .into_iter()
        .map(|l| json!([l.start, l.end, l.index, l.columns]))
        .collect::<Vec<_>>();
    assert_eq!(Value::Array(result), data["lanes"]);
}
