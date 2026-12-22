use super::{DESCRIPTION_LIMIT, Field};
use resona_library::Entry;
use serde_json::json;

#[test]
fn title_patches_only_meaningful_edits() {
    let entry = Entry::new("meeting", "Исходное название");
    let original = entry.title.as_str();
    for unchanged in ["\t\u{feff}\n", " Исходное название\r\n"] {
        assert_eq!(Field::Title.patch(&entry, original, unchanged), None);
    }
    assert_eq!(
        Field::Title.patch(&entry, original, " \u{feff}Новый  план\nвстречи "),
        Some(json!({"title":"Новый  план\nвстречи","titleSource":"manual"}))
    );
}

#[test]
fn clearing_legacy_preview_saves_an_explicit_empty_description() {
    let mut entry = Entry::new("meeting", "Fixture");
    entry.notes = "# Heading\n- **Decision** about Friday".into();
    let field = Field::Description;
    let original = field.original(&entry);
    assert_eq!(original, "Decision about Friday");
    assert_eq!(
        field.patch(&entry, &original, "Decision\n about Friday"),
        None
    );
    assert_eq!(
        field.patch(&entry, &original, "\r\n\u{a0}\u{feff} "),
        Some(json!({"description":"","descriptionSource":"manual"}))
    );
    entry.description = Some(String::new());
    assert_eq!(field.original(&entry), "");
}

#[test]
fn description_normalizes_whitespace_and_keeps_complete_unicode_characters() {
    let entry = Entry::new("meeting", "Fixture");
    let field = Field::Description;
    assert_eq!(
        field.patch(&entry, "", " \tПлан\r\n на\u{a0}\u{feff}пятницу  🎧 "),
        Some(json!({"description":"План на пятницу 🎧","descriptionSource":"manual"}))
    );
    for space in [1, 2] {
        let prefix = "я".repeat(DESCRIPTION_LIMIT - space);
        let patch = field.patch(&entry, "", &format!("{prefix}🎧!")).unwrap();
        let expected = if space == 1 { prefix } else { prefix + "🎧" };
        assert_eq!(patch["description"], expected);
    }
}
