use super::{
    Goal, Guide, Language, Phase, Resona, Result, Signal, Step, click, ensure, exercise, keys, px,
};
use crate::{Profile, help::Help, settings::Tab};
use anyhow::Context as _;
use gpui::{AnyWindowHandle, TestAppContext, size};
use serde_json::{Value, json};

#[gpui::test]
fn mac_setup(cx: &mut TestAppContext) {
    check_setup(cx).unwrap();
    for (saved, resumed) in [(Step::Keys, Step::Keys), (Step::Trial, Step::Model)] {
        check_resume(cx, saved, resumed).unwrap();
    }
}

fn check_setup(cx: &mut TestAppContext) -> Result<()> {
    assert!(!cfg!(feature = "installed"));
    let temp = tempfile::tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=ru".into(),
    ];
    let profile = Profile::load_with_args(args.clone())?;
    ensure!(profile.phase == Phase::Welcome && profile.lang == Language::Ru);
    cx.update(crate::editor::init);
    let handle = cx.open_window(size(px(560.), px(410.)), move |win, cx| {
        Resona::new(profile, win, cx)
    });
    let window: AnyWindowHandle = handle.into();
    cx.update(|cx| {
        window.update(cx, |_, win, cx| -> Result<()> {
            let root = win.root::<Resona>().flatten().expect("missing setup root");
            exercise(&root, win, cx)?;
            for (goal, key_sequence) in [
                (Goal::Dictation, &["tab", "enter"][..]),
                (Goal::Meeting, &["shift-tab", "space"][..]),
            ] {
                let before = root.read(cx).profile.library.settings().clone();
                root.update(cx, |app, cx| app.open_settings(Tab::System, cx));
                win.draw(cx).clear(cx);
                let setup = root
                    .read(cx)
                    .appearance
                    .observed_bounds("device-heading", 1)
                    .context("missing setup button in System settings")?
                    .center();
                click(setup.x.into(), setup.y.into(), win, cx);
                ensure!(root.read(cx).help == Help::Setup);
                let close = win
                    .focused(cx)
                    .expect("help close button did not gain focus");
                keys(win, cx, &["tab", "shift-tab"])?;
                ensure!(close.is_focused(win));
                keys(win, cx, key_sequence)?;
                ensure!(
                    root.read(cx).help == Help::Closed && root.read(cx).phase == Phase::Guide(goal)
                );
                ensure!(root.read(cx).guide.step == Step::Mic);
                keys(win, cx, &["escape"])?;
                ensure!(root.read(cx).phase == Phase::Library);
                ensure!(root.read(cx).profile.library.settings() == &before);
                ensure!(!temp.path().join("setupGuide.json").exists());
            }
            win.remove_window();
            Ok(())
        })
    })??;
    cx.run_until_parked();
    let profile = Profile::load_with_args(args)?;
    ensure!(profile.phase == Phase::Library && profile.lang == Language::En);
    ensure!(profile.library.entries().is_empty() && !temp.path().join("setupGuide.json").exists());
    Ok(())
}

fn check_resume(cx: &mut TestAppContext, saved: Step, resumed: Step) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let args = [format!("--user-data-dir={}", temp.path().display())];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.start_setup(Some(Goal::Combined), Language::En)?;
    let mut interrupted = Guide {
        welcome: true,
        goal: Some(Goal::Combined),
        step: saved,
        trial: Some("synthetic-trial".into()),
        mic: Signal::Detected,
        system: Signal::Silent,
        ..Default::default()
    };
    interrupted.access.keys_granted = true;
    interrupted.remember(&profile)?;
    drop(profile);
    let resume = temp.path().join("setupGuide.json");
    let data: Value = serde_json::from_slice(&std::fs::read(&resume)?)?;
    ensure!(data == json!({"goal":"combined","step":saved.name(),"welcome":true}));

    let reopened = Profile::load_with_args(args.clone())?;
    let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
        Resona::new(reopened, win, cx)
    });
    let window: AnyWindowHandle = handle.into();
    cx.update(|cx| {
        window.update(cx, |_, win, cx| -> Result<()> {
            win.draw(cx).clear(cx);
            let root = win.root::<Resona>().flatten().expect("missing setup root");
            let app = root.read(cx);
            ensure!(app.phase == Phase::Guide(Goal::Combined) && app.guide.step == resumed);
            ensure!(app.guide.trial.is_none() && !app.guide.access.keys_granted);
            ensure!(app.guide.mic == Signal::Idle && app.guide.system == Signal::Idle);
            ensure!(!app.guide.include_permission && !app.guide.pending());
            keys(win, cx, &["escape"])?;
            ensure!(root.read(cx).phase == Phase::Library && !resume.exists());
            win.remove_window();
            Ok(())
        })
    })??;
    cx.run_until_parked();
    ensure!(Profile::load_with_args(args)?.library.entries().is_empty());
    Ok(())
}
