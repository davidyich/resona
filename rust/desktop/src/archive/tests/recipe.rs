use super::Mock;
use resona_assistant::{ChatRequest, Provider, Recipes};
use resona_library::{
    Entry, Library,
    sync::{Mode, Options, synchronize},
};
use serde_json::{Value, json};

struct Reply;

impl Provider for Reply {
    fn send(&self, request: ChatRequest<'_>) -> resona_assistant::Result<Value> {
        assert!(request.body.to_string().contains("Ship on Monday"));
        Ok(json!({"choices":[{"message":{"content":"## Decisions\n\nShip on Monday"}}]}))
    }
}

#[test]
fn scheduled_note_survives_sync_and_prevents_a_second_run_on_another_device() -> anyhow::Result<()>
{
    let temp = tempfile::tempdir()?;
    let mut first = Library::open_writable(temp.path().join("first"))?;
    let path = temp.path().join("second");
    let mut second = Library::open_writable(&path)?;
    let now = jiff::civil::date(2026, 12, 18)
        .at(19, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())?
        .timestamp()
        .as_millisecond();
    let recipe = uuid::Uuid::new_v4().to_string();
    let key = format!("{recipe}/weekly/2026-12-18");
    let settings = json!({
        "assistantEnabled":true, "assistantProvider":"deepseek", "assistantModel":"deepseek-v4-flash",
        "keys":{"deepseek":"SYNTHETIC_TOKEN"}, "uiLanguage":"en",
        "recipes":[{"id":recipe, "title":"Decisions", "prompt":"List decisions",
            "repeat":"weekly", "time":"18:00", "weekday":5, "since":0,
            "range":"relative", "days":7, "from":"", "to":"", "types":["meeting"]}]
    });
    first.update_settings(settings.clone())?;
    second.update_settings(settings)?;
    let mut source = Entry::new("meeting", "Planning");
    source.created_at = now - 7_200_000;
    source.status = "ready".into();
    source.notes = "Ship on Monday".into();
    let source_id = source.id.clone();
    first.put(source)?;
    let note = Recipes::default()
        .due(&mut first, now)?
        .unwrap()
        .run(&Reply)?
        .commit(&mut first)?;

    let mut remote = Mock::default();
    let options = |mode| Options {
        mode,
        encrypted: false,
        audio: false,
        passphrase: "",
    };
    assert_eq!(
        synchronize(&mut first, &mut remote, options(Mode::New))?.pushed,
        2
    );
    assert_eq!(
        synchronize(&mut second, &mut remote, options(Mode::Existing))?.pulled,
        2
    );
    drop(second);
    let mut second = Library::open_writable(&path)?;
    let received = second.get(&note).unwrap();
    assert_eq!(received.notes, "## Decisions\n\nShip on Monday");
    assert_eq!(received.extra["recipeId"], recipe);
    assert_eq!(received.extra["recipeRunKey"], key);
    assert_eq!(received.extra["summarySources"], json!([source_id]));
    assert!(second.settings()["recipeRuns"][&recipe].is_null());
    assert!(Recipes::default().due(&mut second, now)?.is_none());
    assert_eq!(second.settings()["recipeRuns"][&recipe], key);
    second.update(&note, json!({"notes":"Reviewed on the other device"}))?;
    assert_eq!(
        synchronize(&mut second, &mut remote, options(Mode::Normal))?.pushed,
        1
    );
    assert_eq!(
        synchronize(&mut first, &mut remote, options(Mode::Normal))?.pulled,
        1
    );
    assert_eq!(
        first.get(&note).unwrap().notes,
        "Reviewed on the other device"
    );
    assert_eq!(first.entries().len(), 2);
    Ok(())
}
