#[cfg(windows)]
use super::Operation;
use super::source;
use crate::Profile;
#[cfg(windows)]
use crate::{Page, Phase, Resona, editor};
use anyhow::{Context as _, Result, ensure};
#[cfg(windows)]
use gpui::{AnyWindowHandle, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use resona_library::{Entry, ImportSource, Library};
#[cfg(windows)]
use serde_json::json;
use std::path::Path;
#[cfg(windows)]
use std::{cell::RefCell, rc::Rc, time::Duration};

#[test]
#[ignore = "requires an isolated, catalog-verified GigaAM v4 in .artifacts/models"]
fn installed_electron_model_is_available_to_dictation_after_restart() -> Result<()> {
    use resona_audio::{Kind, speech::ModelId};
    use std::{fs, sync::atomic::AtomicBool};
    let id = ModelId::Gigaam4;
    let filename = &id.spec().unwrap().filename;
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    let electron = base.join("Electron");
    let destination = base.join("Rust");
    fs::create_dir_all(electron.join("models"))?;
    let old_model = electron.join("models").join(filename);
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.artifacts/models")
            .join(filename),
        &old_model,
    )?;
    let mut old = Library::open_writable(electron.join("vault"))?;
    old.remember_location(&electron)?;
    old.update_settings(
        serde_json::json!({"dictation":"gigaam4", "dictationChosen":true, "listen":true}),
    )?;
    old.put(Entry::new("note", "Synthetic recording"))?;
    drop(old);
    let launch = || Profile::load_with_args([format!("--user-data-dir={}", destination.display())]);
    let mut app = launch()?;
    let source = source::discover(&electron, &destination, app.library.root())?
        .context("missing library")?;
    let upgrade =
        source::upgrade(&source, Some(electron), &destination).context("missing profile")?;
    source::import_local(
        &mut app.library,
        &destination,
        &source,
        &upgrade,
        None,
        None,
        false,
    )?;
    drop(app);
    let app = launch()?;
    ensure!(old_model.is_file());
    let selected = crate::speech::selected(app.library.settings(), Kind::Dictation);
    ensure!(selected == id);
    let store = app.model_store();
    ensure!(store.fallback_dir().is_none());
    let path = store
        .verified(selected, &AtomicBool::new(false))?
        .context("model not transferred")?;
    ensure!(path == app.models().join(filename));
    ensure!(store.resolve(selected)?.as_deref() == Some(path.as_path()));
    Ok(())
}

#[test]
fn confirmed_upgrade_restores_plain_settings_and_preserves_a_new_recording() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let electron = root.join("Electron");
    let profile = root.join("Rust");
    let previous = profile.join("vault");
    let mut old = Library::open_writable(&electron.join("vault"))?;
    old.remember_location(&electron)?;
    old.put(Entry::new("note", "Earlier recording"))?;
    old.update_settings(serde_json::json!({
        "dictation": "parakeet", "repo":"example/archive", "autoSync":true,
        "encrypted": false, "keys":{"token":"synthetic-token"}, "listen":true,
        "hotkey":"Control+Alt", "cliEnabled":true
    }))?;
    drop(old);
    let mut library = Library::open_writable(&previous)?;
    library.remember_location(&profile)?;
    drop(library);
    let mut library = Library::open_exclusive(&previous, || Library::open_writable(&previous))?;
    let source = source::discover(&electron, &profile, &previous)?.context("missing source")?;
    let upgrade =
        source::upgrade(&source, Some(electron.clone()), &profile).context("missing upgrade")?;
    ensure!(!upgrade.use_device && !upgrade.can_complete);
    let setup = serde_json::json!({"onboarded":true, "modelsReviewed":true});
    source::import_local(
        &mut library,
        &profile,
        &source,
        &upgrade,
        Some(&setup),
        None,
        false,
    )?;
    drop(library);
    let imported = resona_library::library_location(&profile, None)?;
    let mut copy = Library::open_exclusive(&imported, || Library::open_writable(&imported))?;
    ensure!(copy.settings()["keys"]["token"] == "synthetic-token");
    ensure!(copy.settings()["autoSync"] == true && copy.settings()["dictation"] == "parakeet");
    ensure!(copy.settings()["cliEnabled"] != true && copy.settings()["onboarded"] == true);
    let new = Entry::new("note", "After the upgrade");
    let id = new.id.clone();
    copy.put(new)?;
    let retry = source::upgrade(&source, Some(electron), &profile).context("missing retry")?;
    ensure!(retry.can_complete);
    source::import_local(&mut copy, &profile, &source, &retry, None, None, true)?;
    ensure!(
        resona_library::library_location(&profile, None)? == imported && copy.get(&id).is_some()
    );
    Ok(())
}

#[test]
fn discovers_the_relocated_protected_library_and_rejects_stale_pointer() -> Result<()> {
    use std::fs;

    let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR"))?;
    let electron = temp.path().join("app-data/Resona");
    let legacy = electron.join("vault");
    let relocated = temp.path().join("Synthetic Documents/Resona (2)");
    let profile = temp.path().join("gpui/Resona Test");
    let current = profile.join("vault");
    for folder in [&legacy, &relocated, &current] {
        fs::create_dir_all(folder)?;
    }
    let id = "00000000-0000-4000-8000-000000000011";
    fs::write(relocated.join(".resona-library"), id)?;
    fs::write(
        relocated.join("settings.box"),
        b"synthetic protected settings",
    )?;
    fs::write(legacy.join("settings.json"), b"{}")?;
    let pointer = electron.join("library-location.json");
    let location = serde_json::to_vec(&serde_json::json!({"path": relocated, "id": id}))?;
    fs::write(&pointer, &location)?;

    let found = source::discover(&electron, &profile, &current)?.context("missing library")?;
    ensure!(found.root() == relocated.canonicalize()?);
    ensure!(found.protected());
    let upgrade = |source: &ImportSource| source::upgrade(source, Some(electron.clone()), &profile);
    ensure!(
        !upgrade(&found)
            .context("missing password fallback")?
            .use_device
    );
    fs::write(relocated.join("master.key"), b"synthetic envelope")?;
    ensure!(upgrade(&found).context("missing upgrade")?.use_device);
    ensure!(source::upgrade(&found, None, &profile).is_none());
    let other = temp.path().join("unrelated");
    fs::create_dir_all(&other)?;
    for file in [".resona-library", "settings.box", "master.key"] {
        fs::copy(relocated.join(file), other.join(file))?;
    }
    let selected = source::selected(&other, &profile, &current)?;
    ensure!(upgrade(&selected).is_none());
    ensure!(fs::read(&pointer)? == location);
    ensure!(fs::read(relocated.join("settings.box"))? == b"synthetic protected settings");

    fs::write(
        relocated.join(".resona-library"),
        "00000000-0000-4000-8000-000000000012",
    )?;
    ensure!(matches!(
        source::discover(&electron, &profile, &current),
        Err(resona_library::Error::Changed)
    ));
    ensure!(upgrade(&found).is_none());

    fs::remove_file(pointer)?;
    let found = source::discover(&electron, &profile, &current)?.context("missing legacy vault")?;
    ensure!(found.root() == legacy.canonicalize()? && !found.protected());
    ensure!(!upgrade(&found).context("missing plain upgrade")?.use_device);
    fs::write(legacy.join("master.key"), b"synthetic envelope")?;
    let older = ImportSource::from_folder(&legacy)?;
    ensure!(upgrade(&older).context("missing vault upgrade")?.use_device);
    ensure!(!legacy.join(".resona-library").exists());
    Ok(())
}

#[test]
fn discovery_skips_missing_profiles_and_the_current_library() -> Result<()> {
    use std::fs;

    let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR"))?;
    let electron = temp.path().join("app-data/Resona");
    let profile = temp.path().join("gpui/Resona Test");
    let current = temp.path().join("Synthetic Documents/Resona");
    fs::create_dir_all(&profile)?;
    fs::create_dir_all(&current)?;
    let id = "00000000-0000-4000-8000-000000000021";
    fs::write(current.join(".resona-library"), id)?;

    ensure!(source::discover(&electron, &profile, &current)?.is_none());
    ensure!(!electron.try_exists()?);
    fs::create_dir_all(&electron)?;
    fs::write(electron.join("settings.json"), b"{}")?;
    ensure!(source::discover(&electron, &profile, &current)?.is_none());
    fs::write(
        electron.join("library-location.json"),
        serde_json::to_vec(&serde_json::json!({"path": current, "id": id}))?,
    )?;
    ensure!(source::discover(&electron, &profile, &current)?.is_none());
    ensure!(matches!(
        source::selected(&electron, &profile, &current),
        Err(resona_library::Error::Inconsistent)
    ));
    ensure!(matches!(
        source::selected(&current, &profile, &current),
        Err(resona_library::Error::Inconsistent)
    ));
    Ok(())
}

#[test]
#[ignore = "requires a synthetic profile generated by reference.mjs --public-025"]
fn public_025_import_survives_profile_restart_and_switch_back() -> Result<()> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../parity/.artifacts")
        .canonicalize()?;
    let run = std::env::var("RESONA_REFERENCE_RUN")?;
    let reference = fixtures.join(&run).canonicalize()?;
    ensure!(reference.parent() == Some(&fixtures) && run.starts_with("dev-"));
    let package: serde_json::Value =
        serde_json::from_slice(&std::fs::read(reference.join("package.json"))?)?;
    ensure!(package["version"] == "0.2.5");
    let original = reference.join("profiles/ru-light").canonicalize()?;
    ensure!(original.starts_with(reference));
    check_profile_copy(&original, 18, None)
}

#[test]
#[ignore = "requires a synthetic meeting produced by rust/tools/meeting.ps1"]
fn hour_import_preserves_both_channels_after_restart() -> Result<()> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.artifacts")
        .canonicalize()?;
    let run = std::env::var("RESONA_MEETING_RUN")?;
    let original = fixtures.join(&run).canonicalize()?;
    ensure!(original.parent() == Some(&fixtures) && run.starts_with("meeting-"));
    check_profile_copy(&original, 1, Some(900))
}

fn check_profile_copy(original: &Path, expected: usize, audio: Option<usize>) -> Result<()> {
    let source = ImportSource::from_folder(original)?;
    ensure!(source.root() == original.join("vault").canonicalize()?);
    ensure!(source.root().starts_with(original));
    let library = Library::open(source.root())?;
    let entries = library.entries();
    ensure!(entries.len() == expected);

    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("test");
    let launch = || Profile::load_with_args([format!("--user-data-dir={}", dir.display())]);
    let mut profile = launch()?;
    let keep = Entry::new("note", "Private to this synthetic Test profile");
    let id = keep.id.clone();
    profile.library.put(keep)?;
    let first = profile.library.root().to_owned();
    profile.library.import_library_copy(&dir, &source, None)?;
    drop(profile);

    let copy = launch()?;
    ensure!(copy.previous_library() == Some(first.as_path()));
    ensure!(copy.library.get(&id).is_none());
    ensure!(copy.library.entries().len() == entries.len());
    let mut tracks = 0;
    for item in entries {
        let imported = copy.library.get(&item.id).context("missing recording")?;
        ensure!(serde_json::to_value(imported)? == serde_json::to_value(item)?);
        for track in &item.tracks {
            ensure!(
                copy.library.read_audio(&item.id, &track.name)?
                    == library.read_audio(&item.id, &track.name)?
            );
            tracks += 1;
        }
    }
    if let Some(total) = audio {
        ensure!(tracks == total);
    }
    eprintln!("Reopened {expected} matching entries and {tracks} identical audio tracks");
    let destination = copy.library.root().to_owned();
    copy.library.activate_previous_library(&dir, &first)?;
    drop(copy);

    let restored = launch()?;
    ensure!(restored.library.get(&id).is_some());
    ensure!(restored.previous_library() == Some(destination.as_path()));
    Ok(())
}

#[cfg(windows)]
async fn protected_import_dialog(
    window: AnyWindowHandle,
    root: &gpui::Entity<Resona>,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    use crate::{Language, media::recovery::MockKeys};
    use gpui::{App, Focusable, Keystroke, Window};
    fn press(key: &'static str, win: &mut Window, cx: &mut App) -> Result<()> {
        let keystroke = Keystroke::parse(key)?;
        win.dispatch_keystroke(keystroke.clone(), cx);
        win.dispatch_event(
            gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
            cx,
        );
        win.draw(cx).clear(cx);
        Ok(())
    }

    let temp = tempfile::tempdir()?;
    let dir = temp
        .path()
        .join("Resona 0.2.5/Синтетические данные")
        .join("ЛокальнаяБиблиотекаБезПробеловДляПроверкиПереноса".repeat(2))
        .join("vault");
    let mut original = Library::open_writable(&dir)?;
    original.update_settings(json!({"uiLanguage":"ru"}))?;
    original.put(Entry::new("note", "Synthetic source"))?;
    original.enable_encryption(&MockKeys, None)?;
    drop(original);
    let source = ImportSource::from_folder(&dir)?;
    let before = std::fs::read(dir.join("settings.box")).context("encrypted source settings")?;
    window.update(cx, |_, win, cx| {
        win.resize(size(px(520.), px(416.)));
        root.read(cx).focus.clone().focus(win, cx);
    })?;
    for (lang, theme, glass) in [
        (Language::Ru, "dark", true),
        (Language::En, "light", false),
        (Language::Ru, "light", true),
        (Language::En, "dark", false),
    ] {
        window.update(cx, |_, win, cx| -> Result<()> {
            root.update(cx, |app, cx| -> Result<()> {
                app.lang = lang;
                app.profile
                    .library
                    .update_settings(json!({"theme":theme, "glass":glass}))?;
                let upgrade = source::upgrade(
                    &source,
                    dir.parent().map(Path::to_owned),
                    app.profile.path(),
                )
                .context("missing local vault")?;
                ensure!(upgrade.use_device);
                app.present_storage_with_device(
                    Operation::Import(source.clone()),
                    Some(upgrade),
                    cx,
                );
                ensure!(
                    app.storage.password.is_none(),
                    "asked for a password before device unlock"
                );
                cx.notify();
                Ok(())
            })?;
            win.draw(cx).clear(cx);
            press("escape", win, cx)?;
            root.update(cx, |app, cx| -> Result<()> {
                ensure!(app.storage.upgrade.is_none());
                app.present_storage(Operation::Import(source.clone()), cx);
                cx.notify();
                Ok(())
            })?;
            win.draw(cx).clear(cx);
            let field = root
                .read(cx)
                .storage
                .password
                .clone()
                .context("missing import password")?;
            ensure!(
                field.focus_handle(cx).is_focused(win),
                "no initial password focus"
            );
            press("shift-tab", win, cx)?;
            ensure!(
                root.read(cx).storage.cancel.is_focused(win),
                "empty password enabled import"
            );
            press("ctrl-k", win, cx)?;
            ensure!(!root.read(cx).search_open);
            press("tab", win, cx)?;
            ensure!(field.focus_handle(cx).is_focused(win));
            field.update(cx, |editor, cx| {
                editor.set_value("wrong synthetic password".into(), cx)
            });
            win.draw(cx).clear(cx);
            press("shift-tab", win, cx)?;
            ensure!(
                root.read(cx).storage.apply.is_focused(win),
                "filled password did not enable import"
            );
            press("enter", win, cx)?;
            ensure!(root.read(cx).storage.busy());
            press("escape", win, cx)?;
            ensure!(root.read(cx).storage.open());
            Ok(())
        })??;
        for _ in 0..400 {
            if window.update(cx, |_, _, cx| !root.read(cx).storage.busy())? {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
        window.update(cx, |_, win, cx| -> Result<()> {
            win.draw(cx).clear(cx);
            let app = root.read(cx);
            ensure!(app.storage.error.is_some() && app.profile.library.is_writable());
            ensure!(
                app.storage
                    .password
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .value()
                    .is_empty(),
                "rejected password would be reused"
            );
            ensure!(
                app.storage
                    .password
                    .as_ref()
                    .unwrap()
                    .focus_handle(cx)
                    .is_focused(win)
            );
            let scroll = app.storage.scroll.clone();
            let (track, _) = app
                .storage
                .scrollbar
                .painted_geometry()
                .context("missing dialog scrollbar")?;
            ensure!(track.right() == scroll.bounds().right());
            ensure!(
                scroll.max_offset().y > px(0.) && scroll.max_offset().x == px(0.),
                "expected vertical overflow only, got {:?}",
                scroll.max_offset()
            );
            for position in ["start", "end"] {
                if position == "end" {
                    for _ in 0..5 {
                        press("pagedown", win, cx)?;
                        if scroll.offset().y <= -scroll.max_offset().y {
                            break;
                        }
                    }
                    ensure!(scroll.offset().y < px(0.));
                }
                #[cfg(feature = "gpu-probe")]
                {
                    let frame = win.render_to_image()?;
                    // The button is inset by the exterior margin and dialog padding.
                    // Sample the label on the very first frame after a failed attempt.
                    let scale = win.scale_factor();
                    let x = |n: f32| frame.width() - (n * scale).round() as u32;
                    let y = |n: f32| frame.height() - (n * scale).round() as u32;
                    let fill = i16::from(frame.get_pixel(x(45.), y(55.))[1]);
                    let contrast = (x(84.)..x(50.))
                        .flat_map(|i| (y(63.)..y(47.)).map(move |j| (i, j)))
                        .filter(|&(i, j)| (i16::from(frame.get_pixel(i, j)[1]) - fill).abs() >= 78)
                        .count();
                    ensure!(
                        contrast > 12,
                        "low contrast on {theme} {position}, {contrast} pixels"
                    );
                    if let Some(output) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                        frame.save(
                            std::path::PathBuf::from(output)
                                .join(format!("storage-{}-{theme}-{position}.png", lang.code())),
                        )?;
                    }
                }
            }
            press("escape", win, cx)?;
            let app = root.read(cx);
            ensure!(!app.storage.open() && app.storage.password.is_none());
            ensure!(
                app.focus.is_focused(win),
                "focus did not return to settings"
            );
            ensure!(app.page == Page::Settings && !app.search_open);
            Ok(())
        })??;
    }
    ensure!(std::fs::read(dir.join("settings.box"))? == before);
    // Replace the source after selection. Never retry a stale path or keep
    // the previous password in the folder picker.
    std::fs::write(
        dir.join(".resona-library"),
        "00000000-0000-4000-8000-000000000011",
    )?;
    window.update(cx, |_, _, cx| {
        root.update(cx, |app, cx| {
            app.present_storage(Operation::Import(source), cx);
            app.storage
                .password
                .as_ref()
                .unwrap()
                .update(cx, |editor, cx| {
                    editor.set_value("unrelated synthetic password".into(), cx)
                });
            app.change_storage(cx);
        });
    })?;
    for _ in 0..100 {
        if window.update(cx, |_, _, cx| !root.read(cx).storage.busy())? {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    window.update(cx, |_, win, cx| -> Result<()> {
        win.draw(cx).clear(cx);
        let panel = &root.read(cx).storage;
        ensure!(matches!(panel.dialog, Some(Operation::ChooseImport)));
        ensure!(panel.error.is_some() && panel.password.is_none() && panel.apply.is_focused(win));
        press("escape", win, cx)?;
        Ok(())
    })??;
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires an interactive Windows session with D3D11 and DPAPI"]
fn native_storage_conversion_relocation_and_recovery() -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("resona-storage-test-")
        .tempdir()?;
    let profile_dir = temp.path().join("profile");
    let target = temp.path().join("moved");
    std::fs::create_dir(&target)?;
    let args = [
        format!("--user-data-dir={}", profile_dir.display()),
        "--lang=en".into(),
        "--size=560x650".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.library.update_settings(json!({"listen":false,"cliEnabled":false,"autoSync":false,"recipes":[],"schedules":{},"events":[],"modelsReviewed":true,"onboarded":true,"uiLanguage":"en","assistantEnabled":false}))?;
    let source = profile.library.root().to_owned();
    let mut note = Entry::new("note", "Synthetic meeting");
    note.status = "ready".to_owned();
    note.notes = "Persistent synthetic note".into();
    let id = note.id.clone();
    profile.library.put(note)?;
    profile
        .library
        .write_audio(&id, "system-000001.flac", b"fixture")?;
    std::fs::write(source.join("other.txt"), b"unmanaged")?;
    let destination = target.clone();
    let outcome = Rc::new(RefCell::new(None));
    let probe = outcome.clone();
    gpui_platform::application().run(move |cx| {
        editor::init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    profile.size,
                    cx,
                ))),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    let mut app = Resona::new(profile, win, cx);
                    app.phase = Phase::Library;
                    app.page = Page::Settings;
                    app.settings_tab = crate::settings::Tab::Data;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let result = async {
                let window: AnyWindowHandle = open.await?.into();
                let root = window.update(cx, |root, win, cx| {
                    win.resize(size(px(560.), px(650.)));
                    win.draw(cx).clear(cx);
                    root.downcast::<Resona>()
                        .ok()
                        .context("missing storage root")
                })??;
                for step in 0..3 {
                    window.update(cx, |_, win, cx| -> Result<()> {
                        root.update(cx, |app, cx| -> Result<()> {
                            ensure!(app.storage_available());
                            app.storage.dialog = Some(match step {
                                0 => Operation::Encrypt,
                                1 => Operation::target(
                                    destination.clone(),
                                    app.profile.path(),
                                    &app.profile.library,
                                )?,
                                _ => Operation::Decrypt,
                            });
                            cx.notify();
                            Ok(())
                        })?;
                        win.draw(cx).clear(cx);
                        root.update(cx, |app, cx| -> Result<()> {
                            app.change_storage(cx);
                            ensure!(app.storage.busy());
                            ensure!(!app.profile.library.is_writable());
                            ensure!(
                                app.profile
                                    .library
                                    .update_settings(json!({"theme":"dark"}))
                                    .is_err()
                            );
                            ensure!(app.storage.dismiss() && app.storage.dialog.is_some());
                            Ok(())
                        })?;
                        win.draw(cx).clear(cx);
                        Ok(())
                    })??;
                    for _ in 0..400 {
                        if window.update(cx, |_, _, cx| !root.read(cx).storage.busy())? {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(10))
                            .await;
                    }
                    window.update(cx, |_, win, cx| -> Result<()> {
                        win.draw(cx).clear(cx);
                        let app = root.read(cx);
                        ensure!(!app.storage.busy() && app.profile.library.is_writable());
                        ensure!(
                            app.storage.error.is_none(),
                            "storage operation failed {:?}",
                            app.storage.error
                        );
                        ensure!(app.profile.library.encrypted() == (step != 2));
                        if step == 0 {
                            ensure!(matches!(app.storage.dialog, Some(Operation::Done)))
                        }
                        if step == 1 {
                            let lib = &app.profile.library;
                            ensure!(lib.root() == destination);
                            let password = lib.library_password()?;
                            let recovered = resona_library::Library::open_with_password(
                                &destination,
                                &password,
                            )?;
                            ensure!(recovered.recovered());
                            ensure!(!lib.recovered());
                            ensure!(recovered.entries()[0].notes == "Persistent synthetic note");
                        }
                        root.update(cx, |app, _| {
                            app.storage.dismiss();
                        });
                        Ok(())
                    })??;
                }
                protected_import_dialog(window, &root, cx).await?;
                window.update(cx, |_, win, _| win.remove_window())?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            *probe.borrow_mut() = Some(result);
            cx.update(|cx| cx.quit());
        })
        .detach()
    });
    outcome.take().context("missing conversion outcome")??;
    let reopened = Profile::load_with_args(args)?;
    ensure!(reopened.library.root() == target && !reopened.library.encrypted());
    ensure!(
        reopened.library.get(&id).context("missing note")?.notes == "Persistent synthetic note"
    );
    ensure!(reopened.library.read_audio(&id, "system-000001.flac")? == b"fixture");
    ensure!(std::fs::read(source.join("other.txt"))? == b"unmanaged");
    ensure!(!target.join("other.txt").exists());
    Ok(())
}

#[test]
fn explicit_import_offers_only_a_marked_documents_library_and_respects_the_pointer() -> Result<()> {
    use std::fs;
    let temp = tempfile::tempdir()?;
    let docs = temp.path().join("Synthetic Documents");
    let vault = docs.join("Resona");
    let profile = temp.path().join("test");
    let current = profile.join("vault");
    let electron = temp.path().join("legacy");
    fs::create_dir_all(&current)?;
    fs::create_dir_all(&vault)?;
    fs::write(vault.join("settings.json"), b"{}")?;
    let find = || source::find_for_import(&electron, &profile, &current, || Some(docs.clone()));
    ensure!(find()?.is_none());
    fs::write(
        vault.join(".resona-library"),
        "00000000-0000-4000-8000-000000000022",
    )?;
    ensure!(find()?.context("missing marked library")?.root() == vault.canonicalize()?);
    fs::create_dir(&electron)?;
    fs::write(electron.join("library-location.json"), b"{}")?;
    ensure!(find().is_err());
    Ok(())
}
