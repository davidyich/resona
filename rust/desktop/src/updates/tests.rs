use super::{
    feed::{Feed, Response},
    release::TEST,
    *,
};
use crate::{Profile, style::Language};
use serde_json::{Value, json};
use std::fs;

const BYTES: &[u8] = b"synthetic-package";

#[test]
fn installer_requires_its_own_channel_and_preserves_a_custom_path() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("Resona с пробелами");
    fs::create_dir(&dir)?;
    let exe = dir.join("resona.exe");
    fs::write(&exe, BYTES)?;
    assert!(Platform::installation(&exe).is_none());
    let (own, other) = if TEST {
        (".gpui-Test", ".gpui-Stable")
    } else {
        (".gpui-Stable", ".gpui-Test")
    };
    fs::write(dir.join(own), crate::profile::VERSION)?;
    assert!(Platform::installation(&exe).is_none());
    fs::write(dir.join("Uninstall.exe"), BYTES)?;
    assert_eq!(Platform::installation(&exe), Some(dir.as_path()));
    assert!(Platform::installation(&dir.join("Uninstall.exe")).is_none());
    fs::write(dir.join(other), "other")?;
    assert!(Platform::installation(&exe).is_none());
    Ok(())
}

#[cfg(windows)]
pub(crate) fn exercise_version(
    root: &gpui::Entity<Resona>,
    win: &mut gpui::Window,
    cx: &mut gpui::App,
) -> anyhow::Result<()> {
    use crate::help::Help;
    use anyhow::{Context as _, ensure};
    use gpui::Keystroke;
    let lang = root.read(cx).lang;
    let narrow = win.viewport_size().width <= gpui::px(780.);
    let prefs = root.read(cx).profile.library.settings().clone();
    for (language, key, glass, theme) in [
        (Language::Ru, None, false, "dark"),
        (Language::En, Some("enter"), false, "light"),
        (Language::Ru, Some("space"), true, "light"),
        (Language::En, None, true, "dark"),
    ] {
        root.update(cx, |app, cx| {
            app.lang = language;
            if !TEST {
                app.updates.latest = Some(semver::Version::new(1, 2, 3));
            }
            app.notification = None;
            app.profile
                .library
                .update_settings(json!({"glass":glass,"theme":theme}))
                .unwrap();
            app.collapsed = false;
            app.drawer = narrow;
            // Hold the local cache scan open. A real check must queue without contacting GitHub.
            app.updates.running = Some((Action::Restore, Arc::new(Job::new(60))));
            cx.notify();
        });
        win.draw(cx).clear(cx);
        if narrow || cfg!(feature = "gpu-probe") {
            // Finish the drawer entrance and the previous dialog's exit before measuring.
            std::thread::sleep(Duration::from_millis(280));
            win.draw(cx).clear(cx);
        }
        let observed = &root.read(cx).appearance;
        let button = observed
            .observed_bounds("sidebar-header", 0)
            .context("missing version button")?;
        let collapse = observed
            .observed_bounds("sidebar-header", 1)
            .context("missing collapse button")?;
        ensure!(
            button.size.height == collapse.size.height
                && button.right() <= collapse.left()
                && collapse.top() == gpui::px(216.) - collapse.right(),
            "version {button:?}, collapse {collapse:?}"
        );
        let close = observed
            .observed_bounds("window-buttons", 2)
            .context("missing close button")?;
        ensure!(
            close.top() == win.viewport_size().width - close.right(),
            "window close {close:?}"
        );
        for i in [0, 1] {
            let other = observed
                .observed_bounds("window-buttons", i)
                .context("missing window button")?;
            ensure!(other.size.height == close.size.height && other.top() == close.top());
        }
        #[cfg(feature = "gpu-probe")]
        if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
            let size = if narrow { "narrow" } else { "wide" };
            win.render_to_image()?.save(
                std::path::PathBuf::from(dir).join(format!("version-{size}-{theme}-{glass}.png")),
            )?;
        }
        if let Some(key) = key {
            let keystroke = Keystroke::parse(key)?;
            win.dispatch_keystroke(keystroke.clone(), cx);
            win.dispatch_event(
                gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
                cx,
            );
            win.draw(cx).clear(cx);
        } else {
            let center = button.center();
            crate::setup::render_test::click(center.x.into(), center.y.into(), win, cx);
        }
        let app = root.read(cx);
        ensure!(
            app.help == Help::Updates && app.updates.queued_check,
            "version activation failed for {key:?}, page {:?}",
            app.help
        );
        ensure!(
            app.appearance
                .observed_bounds("support-dialog", 0)
                .is_some()
        );
        #[cfg(feature = "gpu-probe")]
        if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
            eprintln!(
                "Updates theme={theme}, requested glass={glass}, effective glass={}",
                app.palette.glass
            );
            let start = Instant::now();
            let mut frames = vec![];
            for ms in [0, 40, 100, 160, 220, 260] {
                if ms > 0 {
                    std::thread::sleep(Duration::from_millis(ms).saturating_sub(start.elapsed()));
                    win.draw(cx).clear(cx);
                }
                let top = root
                    .read(cx)
                    .appearance
                    .observed_bounds("support-dialog", 0)
                    .context("missing dialog")?
                    .top();
                frames.push((start.elapsed().as_millis(), top, win.render_to_image()?));
            }
            for (index, (time, top, image)) in frames.iter().enumerate() {
                eprintln!("Updates frame {index}: {time}ms, y={top:?}");
                image.save(
                    std::path::PathBuf::from(&dir)
                        .join(format!("updates-{theme}-{glass}-{index}.png")),
                )?;
            }
            ensure!(
                frames.windows(2).all(|pair| pair[0].1 >= pair[1].1),
                "updates dialog moved backwards"
            );
            ensure!(frames[4].1 == frames[5].1, "updates dialog did not settle");
        }
        win.dispatch_keystroke(Keystroke::parse("escape")?, cx);
        win.draw(cx).clear(cx);
        let app = root.read(cx);
        ensure!(
            app.help == Help::Closed
                && !app.updates.queued_check
                && app.support.version.is_focused(win),
            "version focus after Escape ({key:?})"
        );
    }
    root.update(cx, |app, cx| {
        app.lang = lang;
        app.profile
            .library
            .update_settings(json!({"glass":prefs["glass"],"theme":prefs["theme"]}))
            .unwrap();
        app.updates.running = None;
        app.updates.latest = None;
        app.drawer = false;
        cx.notify();
    });
    if narrow {
        // The closing drawer still intercepts clicks on the page behind it.
        win.draw(cx).clear(cx);
        std::thread::sleep(Duration::from_millis(280));
        win.draw(cx).clear(cx);
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn exercise(
    root: &gpui::Entity<Resona>,
    win: &mut gpui::Window,
    cx: &mut gpui::App,
) -> anyhow::Result<()> {
    use crate::help::Help;
    root.update(cx, |app, cx| {
        app.help = Help::WhatsNew;
        cx.notify();
    });
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| {
        app.help = Help::Updates;
        app.updates.offer = Some(Offer::Available(release(), cache::now()));
        cx.notify();
    });
    anyhow::ensure!(root.read(cx).update_window(win));
    win.draw(cx).clear(cx);
    for restart in [true, false] {
        if restart && TEST {
            continue;
        }
        root.update(cx, |app, cx| {
            app.updates.restart = restart;
            app.updates.offer = Some(Offer::Ready(Entry {
                release: release::latest(&channel()["feed"], Platform::Dmg).unwrap(),
                directory: app.profile.path().join("mock-dmg"),
                checked_at: cache::now(),
                platform: Platform::Dmg,
                complete: true,
                authenticated: true,
            }));
            cx.notify();
        });
        win.draw(cx).clear(cx);
        root.update(cx, |app, cx| {
            anyhow::ensure!(!app.ready_to_open(win.window_handle().window_id(), cx));
            anyhow::Ok(())
        })?;
    }
    root.update(cx, |app, cx| {
        app.updates.failed(Issue::Access);
        cx.notify();
    });
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| {
        app.close_help(win, cx);
        cx.notify();
    });
    anyhow::ensure!(!root.read(cx).update_window(win));
    if !TEST {
        exercise_version(root, win, cx)?;
    }
    Ok(())
}
fn reference() -> Value {
    serde_json::from_str(include_str!("reference.json")).unwrap()
}
fn channel() -> Value {
    let mut source = reference()[if TEST { "test" } else { "release" }].take();
    for item in source["feed"].as_array_mut().unwrap() {
        if let Some(tag) = item["tag_name"].as_str() {
            item["tag_name"] = format!("rust-{tag}").into();
        }
    }
    source
}

fn release() -> release::Release {
    release::latest(&channel()["feed"], Platform::Zip).unwrap()
}

struct Synthetic {
    data: Vec<u8>,
    interrupt: bool,
    issue: Option<Issue>,
}
impl Synthetic {
    fn new(data: impl Into<Vec<u8>>) -> Self {
        Self {
            data: data.into(),
            interrupt: false,
            issue: None,
        }
    }
    fn list() -> Self {
        Self::new(channel()["feed"].to_string())
    }
}
impl Feed for Synthetic {
    fn stream(&mut self, id: Option<u64>, job: &Job, sink: &mut feed::Sink<'_>) -> Result<()> {
        if let Some(id) = id {
            assert_eq!(id, 23);
        }
        if let Some(problem) = self.issue {
            return Err(problem);
        }
        for block in self.data.chunks(7) {
            sink(block)?;
            if self.interrupt {
                job.cancel();
            }
        }
        Ok(())
    }
}

#[cfg(not(feature = "test-channel"))]
#[test]
fn every_launch_checks_but_only_the_first_success_per_profile_counts() {
    let profile = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let mut flags = Vec::new();
    for path in [profile.path(), profile.path(), other.path()] {
        let cache = Cache::new(path, Platform::Zip);
        let result = startup::check(
            &cache,
            Some(startup::DEFAULT_ORIGIN),
            |url, daily| {
                assert_eq!(url.as_str(), "https://devos.run/resona/v1/latest");
                flags.push(daily);
                Some("0.3.5".to_owned())
            },
            &mut Synthetic::list(),
        );
        assert_eq!(result, Some(semver::Version::new(0, 3, 5)));
    }
    assert_eq!(flags, [true, false, true]);
    let cache = Cache::new(profile.path(), Platform::Zip);
    let date = std::fs::read_to_string(profile.path().join("updates/daily-check")).unwrap();
    let today: jiff::civil::Date = date.parse().unwrap();
    assert_eq!(date, today.to_string());
    let tomorrow = today.tomorrow().unwrap();
    assert!(cache.needs_daily_check(tomorrow).unwrap());
    cache.record_daily_check(tomorrow).unwrap();
    assert!(!cache.needs_daily_check(tomorrow).unwrap());
    cache.clear().unwrap();
    assert!(cache.needs_daily_check(tomorrow).unwrap());
}

#[cfg(not(feature = "test-channel"))]
#[test]
fn launch_falls_back_to_public_releases_without_touching_packages() {
    let profile = tempfile::tempdir().unwrap();
    let cache = Cache::new(profile.path(), Platform::Zip);
    for origin in [
        None,
        Some("http://insecure.test"),
        Some("https://user@unsafe.test"),
        Some("https://example.org/?token=value"),
    ] {
        assert_eq!(
            startup::check(
                &cache,
                origin,
                |_, _| panic!("unexpected service call"),
                &mut Synthetic::list()
            ),
            Some(release().version)
        );
    }
    assert!(!profile.path().join("updates").exists());
    let entry = cache.begin(release(), cache::now()).unwrap();
    let origin = Some("https://updates.example.org");
    for reply in [
        None,
        Some("9.0.0-beta.1"),
        Some("https://untrusted.test/installer"),
    ] {
        assert_eq!(
            startup::check(
                &cache,
                origin,
                |url, daily| {
                    assert_eq!(url.as_str(), "https://updates.example.org/v1/latest");
                    assert!(daily);
                    reply.map(String::from)
                },
                &mut Synthetic::list()
            ),
            Some(release().version)
        );
        assert!(entry.directory.exists());
        assert!(!profile.path().join("updates/daily-check").exists());
    }
    let mut offline = Synthetic::list();
    offline.issue = Some(Issue::Network);
    assert_eq!(
        startup::check(&cache, origin, |_, _| None, &mut offline),
        None
    );
}

#[test]
fn ignores_releases_from_the_other_update_channel() {
    let mut feed = channel()["feed"].take();
    let tag = if TEST { "v99.0.0-beta.1" } else { "v99.0.0" };
    feed.as_array_mut().unwrap().push(json!({
        "tag_name": tag, "prerelease": TEST, "draft": false
    }));
    feed.as_array_mut().unwrap().push(json!({
        "tag_name": if TEST { "rust-v99.0.0-beta.1" } else { "rust-v99.0.0" },
        "prerelease": !TEST, "draft": false
    }));
    assert_eq!(release::latest(&feed, Platform::Zip).unwrap(), release());
}

#[test]
fn matches_channel_notes_and_manifest() {
    let source = channel();
    for row in source["versions"].as_array().unwrap() {
        assert_eq!(
            release::version(row[0].as_str().unwrap()).is_some(),
            row[1],
            "{row}"
        );
    }
    for format in [Platform::Exe, Platform::Dmg, Platform::Zip] {
        let actual = release::latest(&source["feed"], format).unwrap();
        let expected = &source["expected"][format.code()];
        assert_eq!(actual.version.to_string(), expected["version"]);
        assert_eq!(actual.preview, expected["preview"]);
        assert_eq!(actual.notes, expected["notes"]);
        let asset = actual.asset.unwrap();
        assert_eq!(asset.name, expected["asset"]["name"]);
        assert_eq!(asset.id, expected["asset"]["id"]);
        assert_eq!(asset.size, expected["asset"]["size"]);
        assert_eq!(asset.digest, expected["asset"]["digest"]);
    }
    for row in reference()["notes"].as_array().unwrap() {
        let body = row[0].as_str().unwrap();
        assert_eq!(release::notes(body, Language::En), row[1]);
        assert_eq!(release::notes(body, Language::Ru), row[2]);
    }
    for row in reference()["links"].as_array().unwrap() {
        assert_eq!(
            release::safe_link(row[0].as_str().unwrap()),
            row[1],
            "{row}"
        );
    }
    let long = format!("## English\n{}\n## Русский\nПеревод", "a".repeat(14500));
    assert_eq!(release::notes(&long, Language::Ru), "Перевод");
    assert_eq!(release::notes(&long, Language::En).len(), 12000);

    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path(), Platform::Zip);
    let mut entry = cache.begin(release(), 1700000000000).unwrap();
    entry.complete = true;
    entry.write(Some(&"b".repeat(64))).unwrap();
    let raw = fs::read(entry.directory.join("package.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&raw).unwrap(),
        source["manifest"]
    );
}

#[test]
fn invalid_packages_cannot_fall_back_to_older_build() {
    for (field, v) in [
        ("id", json!(0)),
        ("id", json!(9007199254740992u64)),
        ("size", json!(0)),
        ("size", json!(1073741825)),
        ("digest", json!(format!("sha256:{}", "A".repeat(64)))),
        ("name", json!("../other")),
        ("state", json!("new")),
    ] {
        let mut input = channel()["feed"].take();
        input.as_array_mut().unwrap().last_mut().unwrap()["assets"][2][field] = v;
        let found = release::latest(&input, Platform::Zip).unwrap();
        assert_eq!(found.version, release().version);
        assert!(found.asset.is_none(), "{field}");
    }
    assert_eq!(
        release::latest(&json!({}), Platform::Zip),
        Err(Issue::Network)
    );
    assert_eq!(
        release::latest(&json!([]), Platform::Zip),
        Err(Issue::Package)
    );
}

#[test]
fn typed_api_and_uncredentialed_cdn_only() {
    let auth = TEST.then_some("synthetic-value");
    let response = |code, location: Option<&str>| Response {
        code,
        location: location.map(str::to_owned),
        body: Box::new(std::io::empty()),
    };
    let cdn = "https://release-assets.githubusercontent.com/package?probe=1";
    let mut calls = 0;
    let _ = feed::exchange(Some(9), auth, |url, accept, token| {
        calls += 1;
        assert_eq!(accept, "application/octet-stream");
        Ok(if calls == 1 {
            assert_eq!(
                url,
                format!(
                    "https://api.github.com/repos/{}/releases/assets/9",
                    release::REPO
                )
            );
            assert_eq!(token, auth);
            response(302, Some(cdn))
        } else {
            assert_eq!(url, cdn);
            assert!(token.is_none());
            response(200, None)
        })
    })
    .unwrap();
    assert_eq!(calls, 2);
    for url in [
        "https://githubusercontent.com/path",
        "http://example.githubusercontent.com/path",
        "https://example.githubusercontent.com.other.invalid/",
        "https://user@example.githubusercontent.com/",
    ] {
        let result = feed::exchange(Some(1), auth, |_, _, _| Ok(response(302, Some(url))));
        assert!(matches!(result, Err(Issue::Package)));
    }
    for code in [401, 403, 404] {
        let result = feed::exchange(None, auth, |url, accept, _| {
            assert!(url.ends_with("/releases?per_page=100"));
            assert_eq!(accept, "application/vnd.github+json");
            Ok(response(code, None))
        });
        assert!(matches!(result, Err(Issue::Access)));
    }
}

#[test]
fn current_release_hides_older_notes_and_refresh_invalidates_replaced_assets() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new(tmp.path(), Platform::Zip);
    let job = Job::new(30);
    let Offer::Available(r, when) = cache.check(&mut Synthetic::list(), &job).unwrap() else {
        panic!("expected a new release")
    };
    let entry = cache
        .download(r.clone(), when, &mut Synthetic::new(BYTES), &job)
        .unwrap();
    let mut changed = channel()["feed"].take();
    changed.as_array_mut().unwrap().last_mut().unwrap()["assets"][2]["id"] = 999.into();
    assert!(matches!(
        cache.check(&mut Synthetic::new(changed.to_string()), &job),
        Ok(Offer::Available(..))
    ));
    assert!(!entry.directory.exists());
    cache.installed = r.version;
    assert!(
        matches!(cache.check(&mut Synthetic::list(),&job),Ok(Offer::Current(r)) if !r.notes.is_empty())
    );
    cache.installed.major += 1;
    assert!(
        matches!(cache.check(&mut Synthetic::list(),&job),Ok(Offer::Current(r)) if r.notes.is_empty())
    );
}

#[test]
fn interrupted_transfer_wrong_size_digest_and_swapped_bytes_never_reach_open() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path(), Platform::Zip);
    for altered in [
        vec![b'x'; BYTES.len()],
        vec![b'x'; BYTES.len() + 1],
        vec![b'x'; BYTES.len() - 1],
    ] {
        assert!(matches!(
            cache.download(
                release(),
                cache::now(),
                &mut Synthetic::new(altered),
                &Job::new(60)
            ),
            Err(Issue::Checksum)
        ));
    }
    let mut source = Synthetic::new(BYTES);
    source.interrupt = true;
    assert!(matches!(
        cache.download(release(), cache::now(), &mut source, &Job::new(60)),
        Err(Issue::Cancelled)
    ));
    let cache_dir = dir
        .path()
        .join(if TEST { "test-updates" } else { "updates" });
    assert_eq!(
        fs::read_dir(cache_dir)
            .unwrap()
            .filter_map(|row| row.ok())
            .filter(|row| row.file_type().unwrap().is_dir())
            .count(),
        0
    );
    let job = Job::new(10);
    let entry = cache
        .download(release(), cache::now(), &mut Synthetic::new(BYTES), &job)
        .unwrap();
    assert_eq!(job.percent.load(Ordering::Relaxed), 99);
    assert_eq!(fs::read(entry.file()).unwrap(), BYTES);
    #[cfg(windows)]
    {
        let mut zone = entry.file().into_os_string();
        zone.push(":Zone.Identifier");
        assert_eq!(fs::read(zone).unwrap(), b"[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    verify_for_open(entry.clone(), &job).unwrap();
    fs::write(entry.file(), vec![0; BYTES.len()]).unwrap();
    assert!(matches!(
        verify_for_open(entry.clone(), &job),
        Err(Issue::Checksum)
    ));
    assert!(!entry.directory.exists());
}

#[cfg(windows)]
#[test]
fn offline_requires_recent_authenticated_metadata_and_a_fresh_hash() {
    let dir = tempfile::tempdir().unwrap();
    let _profile =
        Profile::load_with_args([format!("--user-data-dir={}", dir.path().display())]).unwrap();
    let cache = Cache::new(dir.path(), Platform::Zip);
    let job = Job::new(60);
    let mut entry = cache
        .download(release(), cache::now(), &mut Synthetic::new(BYTES), &job)
        .unwrap();
    assert!(entry.authenticated);
    assert!(cache.restore(&job).unwrap().is_some());
    let mut no_network = Synthetic::list();
    no_network.issue = Some(Issue::Network);
    assert!(matches!(
        cache.check(&mut no_network, &job),
        Ok(Offer::Ready(_))
    ));
    no_network.issue = Some(Issue::Access);
    assert!(matches!(
        cache.check(&mut no_network, &job),
        Err(Issue::Access)
    ));
    entry.checked_at -= 8 * 86400000;
    entry.write(cache.key(false).as_deref()).unwrap();
    assert!(cache.restore(&job).unwrap().is_none());
    let Offer::Ready(entry) = cache.check(&mut Synthetic::list(), &job).unwrap() else {
        panic!()
    };
    let path = entry.directory.join("package.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    data["notes"] = "altered".into();
    fs::write(&path, data.to_string()).unwrap();
    assert!(cache.restore(&job).unwrap().is_none());
    let Offer::Ready(entry) = cache.check(&mut Synthetic::list(), &job).unwrap() else {
        panic!()
    };
    assert_eq!(entry.release.notes, release().notes);
    assert!(cache.restore(&job).unwrap().is_some());
    fs::write(entry.file(), b"modified").unwrap();
    assert!(cache.restore(&job).unwrap().is_none());
    assert!(!entry.directory.exists());
}

#[test]
fn whats_new_after_upgrade_only_once_and_never_during_setup() {
    let tmp = tempfile::tempdir().unwrap();
    let load =
        || Profile::load_with_args([format!("--user-data-dir={}", tmp.path().display())]).unwrap();
    let mut before = load();
    assert!(!before.consume_whats_new());
    before.initialize(json!({"uiLanguage":"ru","modelsReviewed":true,"onboarded":true,"listen":false,"cliEnabled":false}),Language::Ru).unwrap();
    drop(before);
    let file = tmp.path().join("installation.json");
    assert!(!load().consume_whats_new());
    for version in [None, Some("0.1.20"), Some("90.0.0")] {
        let value = json!({"version":1,"appVersion":version,"pendingAccess":false,"language":"ru"});
        fs::write(&file, value.to_string()).unwrap();
        assert_eq!(load().consume_whats_new(), version != Some("90.0.0"));
        assert!(!load().consume_whats_new());
    }
    fs::write(
        &file,
        json!({"version":1,"pendingAccess":true,"language":"ru"}).to_string(),
    )
    .unwrap();
    assert!(!load().consume_whats_new());
}

#[cfg(feature = "gpu-probe")]
#[gpui::test]
fn long_update_notes_scroll_independently(cx: &mut gpui::TestAppContext) {
    use gpui::{AnyWindowHandle, Keystroke, px, size};
    let temp = tempfile::tempdir().unwrap();
    let mut profile =
        Profile::load_with_args([format!("--user-data-dir={}", temp.path().display())]).unwrap();
    profile
        .library
        .update_settings(
            json!({"onboarded":true,"modelsReviewed":true,"listen":false,"autoSync":false}),
        )
        .unwrap();
    cx.update(crate::editor::init);
    let handle = cx.open_window(size(px(1030.), px(748.)), |win, cx| {
        let mut app = Resona::new(profile, win, cx);
        app.phase = Phase::Library;
        app
    });
    let entity = cx.read(|cx| handle.entity(cx)).unwrap();
    let window: AnyWindowHandle = handle.into();
    for (width, height) in [(1030., 748.), (560., 410.)] {
        cx.simulate_window_resize(window, size(px(width), px(height)));
        cx.update(|cx|window.update(cx, |_,win,cx|{
            for lang in [Language::En, Language::Ru] {
                for platform in [Platform::Dmg,Platform::Exe] {
                    entity.update(cx, |app,cx|{
                        app.lang=lang;
                        app.show_support(crate::help::Help::Updates,win,cx);
                        let mut release=release();
                        release.notes="- Long release notes. Подробное описание изменений в приложении.\n".repeat(36);
                        app.updates.restart=platform==Platform::Dmg;
                        app.updates.offer=Some(Offer::Ready(Entry{release,platform,
                            directory:temp.path().to_owned(),checked_at:cache::now(),complete:true,authenticated:true}));
                        app.support.notes.focus(win,cx);
                        cx.notify();
                    });
                    win.draw(cx).clear(cx);
                    let geometry=|cx:&gpui::App| {
                        let observed=&entity.read(cx).appearance;
                        [0,1,2,3].map(|i|observed.observed_bounds("update-body",i).unwrap())
                    };
                    let before=geometry(cx);
                    let [status,notes,hint,actions]=before;
                    let scroll=entity.read(cx).support.notes_scroll().clone();
                    assert!(entity.read(cx).support.notes_indicator());
                    assert!(scroll.max_offset().y>px(400.) && notes.size.height<=px(164.));
                    assert!(status.bottom()<=notes.top() && notes.bottom()<=hint.top());
                    assert!(hint.bottom()<=actions.top() && actions.bottom()<=px(height-16.));
                    assert!(win.dispatch_keystroke(Keystroke::parse("end").unwrap(),cx));
                    win.draw(cx).clear(cx);
                    assert_eq!(geometry(cx),before);
                    assert_eq!(-scroll.offset().y,scroll.max_offset().y);
                    assert!(win.dispatch_keystroke(Keystroke::parse("home").unwrap(),cx));
                    win.draw(cx).clear(cx);
                    assert_eq!(scroll.offset().y,px(0.));
                    entity.update(cx, |app,cx|{
                        let Some(Offer::Ready(entry)) = &mut app.updates.offer else { unreachable!() };
                        entry.release.notes = "- Short".into();
                        cx.notify();
                    });
                    win.draw(cx).clear(cx);
                    assert_eq!(scroll.max_offset().y,px(0.));
                    assert!(!entity.read(cx).support.notes_indicator());
                    let short=geometry(cx);
                    assert!(short[1].size.height<notes.size.height);
                    assert!(short[2].bottom()<=short[3].top() && short[3].bottom()<=px(height-16.));
                }
            }
        })).unwrap();
    }
}
