use resona_library::{
    Entry, Library, Result,
    objects::{NameIndex, groups, new_suggestions, plan_type_change},
};
use serde_json::{Value, json};
use std::{fs, process::Command};

fn fields(e: &Entry) -> Value {
    json!({"id":e.id, "objects":e.objects,
        "objectLinks":e.extra.get("objectLinks").cloned().unwrap_or(json!([])),
        "suggestions":e.extra.get("suggestions").cloned().unwrap_or(json!([]))})
}

#[test]
#[ignore = "uses the local beta.16 TypeScript sources via tsx"]
fn typescript_matches_names_review_graph_and_type_migration() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut lib = Library::open_writable(dir.path())?;
    lib.update_settings(json!({
        "objectMode":"review","showObjects":true,"showTasks":true,"excludedAnalysisTypes":["task"],
        "topicStyles":[{"key":"custom:компании","name":"Компании","icon":"Building2","color":"purple","description":"Деловые контакты"}]
    }))?;
    lib.create_object(json!({"id":"atlas","title":"Atlas","type":"project","at":0,"aliases":["Проект Орбита","secret alias"]}))?;
    let mut other = Entry::new("note", "Team");
    other.status = "ready".into();
    other.objects = vec![
        json!({"id":"team","title":"Орбита 101","type":"custom","customType":"Компании","at":5,"related":["atlas"]}),
        json!({"id":"task1","title":"New task","origin":"manual","type":"task","at":70}),
        json!({"id":"task2","title":"Новая задача","origin":"manual","type":"task","at":71}),
        json!({"id":"url","title":"Link","type":"link","at":60,"url":"https://EXAMPLE.invalid:443/путь"}),
        json!({"id":"secondary","title":" ＡＴＬＡＳ ","type":"project","at":15,"related":["url"]}),
    ];
    lib.put(other)?;
    let mut source = Entry::new("meeting", "Launch");
    source.status = "ready".into();
    source.notes = "Проект выполняет компания Орбита".into();
    source.segments = serde_json::from_value(
        json!([{"channel":"mic","start":1,"end":1200,"text":"Орбита secret secret 101"}]),
    )?;
    let incoming = vec![
        json!({"id":"alias","type":"project","title":"Проект ОРБИТА","at":10,"channel":"mic","evidence":[{"at":10,"channel":"mic","quote":"Проект Орбита"}],"related":["person","idea"]}),
        json!({"id":"direct","type":"project","title":"Atlas","at":0,"noteQuote":"Atlas"}),
        json!({"id":"person","type":"person","title":"Ada","at":3,"related":["direct","unrelated"]}),
        json!({"id":"idea","type":"custom","customType":"Компании","title":"Baker","at":7}),
        json!({"id":"dismiss","type":"term","title":"Test","at":2}),
        json!({"id":"excluded","type":"task","title":"Finish","at":0}),
    ];
    let change = json!({"kind":"save","source":"custom:компании","name":"Клиенты","color":"green","icon":"Shapes"});
    let id = source.id.clone();
    let rev = source.updated_at;
    lib.put(source.clone())?;
    let fixture = dir.path().join("input.json");
    fs::write(
        &fixture,
        serde_json::to_vec(
            &json!({"entries":lib.entries(),"prefs":lib.settings(),"incoming":incoming,"sourceId":id,"change":change}),
        )?,
    )?;
    let output = Command::new("node")
        .args(["--import", "tsx", "tests/objects.mjs"])
        .arg(&fixture)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected: Value = serde_json::from_slice(&output.stdout)?;
    let entries = lib.entries();
    let names = NameIndex::new(&entries);
    assert_eq!(
        names.names(&source.segments, None, &source.notes),
        expected["names"].as_array().unwrap().as_slice()
    );
    assert_eq!(
        names.names(
            &source.segments,
            Some(&["project".into()].into()),
            &source.notes
        ),
        expected["projects"].as_array().unwrap().as_slice()
    );
    let suggestions = new_suggestions(&incoming, &entries, lib.settings(), Some(&source));
    assert_eq!(
        suggestions,
        expected["proposals"].as_array().unwrap().as_slice()
    );
    source
        .extra
        .insert("suggestions".into(), suggestions.into());
    lib.put(source)?;
    let plan = plan_type_change(&lib, &change)?;
    assert_eq!(
        plan.styles,
        expected["styles"].as_array().unwrap().as_slice()
    );
    assert_eq!(
        plan.changes.iter().map(fields).collect::<Vec<_>>(),
        expected["changes"].as_array().unwrap().as_slice()
    );
    lib.review_objects(&id, rev, &["alias", "person"], &["dismiss"])?;
    assert_eq!(fields(lib.get(&id).unwrap()), expected["reviewed"]);
    let graph=groups(&lib).into_iter().map(|g|json!({
        "key":g.key,"owner":g.primary.entry.id,"links":g.links,
        "occurrences":g.occurrences.iter().map(|o|json!({"id":o.entry.id,"topic":o.to_topic(),"when":o.when as i64,"reference":o.reference})).collect::<Vec<_>>()
    })).collect::<Vec<_>>();
    assert_eq!(graph, expected["groups"].as_array().unwrap().as_slice());
    Ok(())
}
