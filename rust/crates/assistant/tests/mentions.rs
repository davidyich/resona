use resona_assistant::{Reference, match_mentions, mention_options};
use resona_library::Entry;
use serde_json::{Value, json};
use std::process::Command;

#[test]
#[ignore = "compares with beta.16 source via local Node and tsx"]
fn dates_aliases_source_types_and_limits() {
    let mut entries = Vec::new();
    for i in 0..58 {
        let mut e = Entry::new(
            if i == 1 {
                "dictation"
            } else if i == 0 {
                "meeting"
            } else {
                "note"
            },
            "Выпуск Ａ",
        );
        let d = jiff::civil::date(2026, 12, 16 + (i % 2))
            .at(13, 0, 0, 0)
            .to_zoned(jiff::tz::TimeZone::system())
            .unwrap();
        e.created_at = d.timestamp().as_millisecond();
        if i != 2 {
            e.status = "ready".into();
        }
        match i {
            0..=4 => {
                e.objects = vec![
                    json!({"id":"p","type":"person","title":"Артём","aliases":["Тёма"]}),
                    json!({"id":"t","type":"task","title":"Задача"}),
                    json!({"id":"md","title":"Файл","type":"file","file":{"name":"Launch.MD","size":1048576}}),
                    json!({"id":"md2","title":"Файл 2","type":"file","file":{"name":"more.md","size":1048577}}),
                ];
                if i == 3 {
                    e.extra.insert("deleted".into(), true.into());
                }
                if i == 4 {
                    e.extra.insert("objectRecord".into(), true.into());
                }
            }
            5 => {
                e.extra.insert("dayKey".into(), "2026-12-17".into());
                e.extra
                    .insert("digestKey".into(), "weekly/2026-12-17".into());
            }
            _ => {}
        }
        entries.push(e);
    }
    let picked = [
        Reference::entry(&entries[0].id),
        Reference::object(&entries[0].id, "t"),
    ];
    let queries = [
        "",
        "выпуск A",
        "тема",
        "16 декабря",
        "December 17",
        "16.12.2026",
        "12/17/2026",
        "2026-12-17",
        "launch.md",
        "Задача",
    ];
    let options = ["ru", "en"]
        .map(|lang| json!({"uiLanguage":lang,"showObjects":true,"showTasks":true}))
        .into_iter()
        .chain([json!({"uiLanguage":"ru","showObjects":false,"showTasks":false})])
        .collect::<Vec<_>>();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.json");
    std::fs::write(
        &path,
        serde_json::to_vec(
            &json!({"entries":entries,"picked":picked,"queries":queries,"options":options}),
        )
        .unwrap(),
    )
    .unwrap();
    let output = Command::new("node")
        .args(["--import", "tsx", "tests/mentions.mjs"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected: Value = serde_json::from_slice(&output.stdout).unwrap();
    for (i, prefs) in options.iter().enumerate() {
        let rows = mention_options(&entries.iter().collect::<Vec<_>>(), prefs);
        let ts = &expected[i];
        assert_eq!(rows.len(), ts["rows"].as_array().unwrap().len());
        for (j, m) in rows.iter().enumerate() {
            assert_eq!(json!(m), ts["rows"][j], "{i}, {j}");
        }
        for (j, q) in queries.iter().enumerate() {
            assert_eq!(
                json!(match_mentions(&rows, &picked, q)),
                ts["matches"][j],
                "{i} query {q}"
            );
        }
    }
}
