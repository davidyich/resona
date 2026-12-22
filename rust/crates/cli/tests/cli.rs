use resona_cli::{CliServer, LibraryIndex};
use resona_library::{Entry, Library};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;
type Result = std::result::Result<(), Box<dyn std::error::Error>>;

const BIN: &str = env!("CARGO_BIN_EXE_resona-cli");
const ID: &str = "01234567-aaaa-bbbb-cccc-abcdef012345";
const HIDDEN: &str = "01234567-aaaa-bbbb-cccc-abcdef012346";
const LONG: &str = "01234567-aaaa-bbbb-cccc-abcdef012347";

fn fixture(profile: &Path) -> resona_library::Result<Library> {
    let mut lib = Library::open_writable(profile.join("vault"))?;
    lib.update_settings(
        json!({"cliEnabled":true,"modelsReviewed":true,"onboarded":true,
        "showTasks":false,"showObjects":true,"showDictations":false}),
    )?;
    let mut entry = Entry::new("meeting", "Planning");
    entry.id = ID.into();
    entry.status = "ready".into();
    lib.put(entry)?;
    lib.update(ID,json!({"notes":"Overview","description":"Résumé","recordingNotes":"Highlights during capture",
        "objects":[
            {"type":"task","id":"task","title":"Hidden task","at":0},
            {"type":"project","id":"atlas","title":"Atlas","description":"Roadmap","aliases":["Атлас"],"at":50},
            {"type":"term","id":"quoted","title":"Enterprise","noteQuote":"Enterprise","at":31}
        ],
        "segments":[
            {"start":4,"end":10,"text":"Полет на ёлку Atlas","channel":"mic"},
            {"start":11,"end":20,"text":"Following reply","channel":"system"}
        ]
    }))?;
    let mut hidden = Entry::new("dictation", "Secret");
    hidden.id = HIDDEN.into();
    hidden.status = "ready".into();
    hidden.notes = "Hidden dictation".into();
    lib.put(hidden)?;
    let mut long = Entry::new("note", "Long");
    long.id = LONG.into();
    long.status = "ready".into();
    long.notes = format!("{}🚀after", "x".repeat(3999));
    lib.put(long)?;
    Ok(lib)
}
fn cli(path: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .env("RESONA_PROFILE", path)
        .output()
        .unwrap()
}

fn data(path: &Path, args: &[&str]) -> Value {
    let result = cli(path, args);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn default_client_connects_only_to_its_own_channel_and_installation() -> Result {
    let temp = tempdir()?;
    let cwd = temp.path();
    let (own, other) = if cfg!(feature = "test-channel") {
        ("Resona Test", "Resona")
    } else {
        ("Resona", "Resona Test")
    };
    let (installed, local) = if cfg!(target_os = "macos") {
        let support = cwd.join("Library/Application Support");
        (support.clone(), support.join("Resona GPUI Sandbox"))
    } else {
        (cwd.join("roaming"), cwd.join("local/Resona GPUI Sandbox"))
    };
    let installed = installed.join("Resona GPUI");
    let (root, unrelated) = if cfg!(feature = "installed") {
        (installed, local)
    } else {
        (local, installed)
    };
    let connect = || {
        Command::new(BIN)
            .current_dir(cwd)
            .env("HOME", cwd)
            .env("APPDATA", cwd.join("roaming"))
            .env("LOCALAPPDATA", cwd.join("local"))
            .env_remove("RESONA_PROFILE")
            .args(["get", ID])
            .output()
    };
    let serve = |path: &Path| -> std::result::Result<CliServer, Box<dyn std::error::Error>> {
        fs::create_dir_all(path)?;
        Ok(CliServer::start(path, &fixture(path)?)?)
    };
    let _wrong_install = serve(&unrelated.join(own))?;
    let _wrong_channel = serve(&root.join(other))?;
    assert_eq!(connect()?.status.code(), Some(1));
    let selected = serve(&root.join(own))?;
    let response = connect()?;
    assert!(response.status.success());
    assert_eq!(serde_json::from_slice::<Value>(&response.stdout)?["id"], ID);
    drop(selected);
    assert_eq!(connect()?.status.code(), Some(1));
    Ok(())
}

#[test]
fn command_statuses_local_auth_and_teardown() -> Result {
    let profile = tempdir()?;
    let root = profile.path();
    let mut lib = fixture(root)?;
    let file = root.join("agent.json");
    assert_eq!(cli(root, &["search", "text", "-2"]).status.code(), Some(2));
    assert_eq!(cli(root, &["get", ID]).status.code(), Some(1));
    let reader = Library::open(root.join("vault"))?;
    assert!(CliServer::start(root, &reader).is_err());
    let mut server = CliServer::start(root, &lib)?;
    assert_eq!(data(root, &["search", "елку"])["hits"][0]["at"], 4);
    let response = data(root, &["get", ID]);
    assert_eq!(
        response["text"],
        "Overview\nAtlas — Roadmap\nEnterprise\nПолет на ёлку Atlas\nFollowing reply"
    );
    assert_eq!(response["next"], Value::Null);
    let refused = cli(root, &["get", HIDDEN]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(
        refused.stdout,
        b"{\"error\":\"Request refused or item unavailable\"}\n"
    );
    let original = fs::read(&file)?;
    let mut fake: Value = serde_json::from_slice(&original)?;
    fake["token"] = "a".repeat(64).into();
    fs::write(&file, serde_json::to_vec(&fake)?)?;
    assert_eq!(cli(root, &["get", ID]).stdout, refused.stdout);
    fs::write(&file, &original)?;
    lib.update(ID, json!({"notes":"Revised"}))?;
    lib.update_settings(json!({"showObjects":false}))?;
    server.refresh(&lib)?;
    assert_eq!(
        data(root, &["get", ID])["text"],
        "Revised\nПолет на ёлку Atlas\nFollowing reply"
    );
    lib.update_settings(json!({"cliEnabled":false}))?;
    server.refresh(&lib)?;
    assert!(!server.is_running());
    assert!(!file.exists());
    assert!(CliServer::start(root, &lib).is_err());
    lib.update_settings(json!({"cliEnabled":true}))?;
    let replacement = CliServer::start(root, &lib)?;
    assert_ne!(original, fs::read(&file)?);
    drop(replacement);
    assert!(!file.exists());
    Ok(())
}

#[test]
fn search_limits_matches_visibility_and_revision_updates() -> Result {
    let profile = tempdir()?;
    let mut lib = fixture(profile.path())?;
    let mut index = LibraryIndex::default();
    let hits = index.search(&lib, "Atlas", 10, 1);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].field, "transcript");
    assert_eq!(hits[1].object_title.as_deref(), Some("Atlas"));
    assert_eq!(
        index.search(&lib, "Атл", 1, 1)[0].object_id.as_deref(),
        Some("atlas")
    );
    assert_eq!(index.search(&lib, "Enterprise", 10, 1)[0].at, None);
    assert!(index.search(&lib, "hidden", 10, 1).is_empty());
    assert_eq!(
        index.search(&lib, "highlights", 10, 1)[0].field,
        "recordingNotes"
    );
    assert_eq!(index.search(&lib, "résumé", 10, 1)[0].field, "description");
    lib.update(ID, json!({"recordingNotes":"Updated"}))?;
    assert!(index.search(&lib, "highlights", 10, 1).is_empty());
    lib.remove(ID)?;
    assert!(index.search(&lib, "Atlas", 10, 1).is_empty());
    Ok(())
}

#[test]
#[ignore = "Builds the original CLI from the current TS checkout with esbuild and tsx"]
fn node_and_native_clients_against_both_servers() -> Result {
    let dir = tempdir()?;
    let profile = dir.path();
    let mut lib = fixture(profile)?;
    let mut edge = Entry::new("meeting", &format!("{}🚀", "T".repeat(239)));
    edge.id = "01234567-aaaa-bbbb-cccc-abcdef012348".into();
    edge.status = "ready".into();
    // Both ends of the 800-unit search windows and the 240-unit title
    // bisect emoji. Cleaned-up whitespace changes the second window offset.
    edge.notes = format!(
        "edgeend {}🚀{}\n\n{}🚀{} edgestart",
        "x".repeat(791),
        "y".repeat(210),
        "a".repeat(347),
        "z".repeat(130)
    );
    edge.recording_notes = Some("😀 @Анна\u{feff}noted\u{85}value".into());
    edge.extra.insert(
        "recordingMentions".into(),
        json!([{"from":3,"to":8,"href":"#resona-object-anna"}]),
    );
    edge.objects.push(json!({"id":"anna","title":"Анна","type":"person","description":"[@Atlas](#resona-object-atlas)","at":0.000001}));
    edge.segments = serde_json::from_value(
        json!([{"channel":"mic","start":1e-7,"end":1,"text":"Wordbound","wordStarts":[1e-7]}]),
    )?;
    lib.put(edge)?;
    let mut tiny = Entry::new("meeting", "Boundary timestamp");
    tiny.id = "01234567-aaaa-bbbb-cccc-abcdef012349".into();
    tiny.status = "ready".into();
    tiny.segments = serde_json::from_value(
        json!([{"channel":"system","start":1e-6,"end":1,"text":"Microsecond","wordStarts":[1e-6]}]),
    )?;
    lib.put(tiny)?;
    let _server = CliServer::start(profile, &lib)?;
    let output = Command::new("node")
        .args(["--import", "tsx", "tests/interop.mjs", BIN])
        .arg(profile)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{}", String::from_utf8_lossy(&output.stdout));
    Ok(())
}
