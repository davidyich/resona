use super::{Goal, Guide, Language, Phase, Signal, Step, models};
use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use serde_json::json;

#[test]
fn routes_choices_and_restarts_match_beta16() -> Result<()> {
    let source: Value = serde_json::from_str(include_str!("reference.json"))?;
    let paths = source["paths"].as_array().context("paths")?;
    let models = source["models"].as_array().context("models")?;
    let resumes = source["resumes"].as_array().context("resumes")?;
    ensure!((paths.len(), models.len(), resumes.len()) == (16, 144, 42));
    for case in paths {
        let goal = [Goal::Access, Goal::Dictation, Goal::Meeting, Goal::Combined]
            .into_iter()
            .find(|g| case[0] == g.name())
            .context("goal")?;
        let steps = goal.steps(case[1] == true, case[2] == true);
        assert_eq!(
            json!(steps.into_iter().map(Step::name).collect::<Vec<_>>()),
            case[3],
            "{case}"
        );
    }
    for case in models {
        let prefs = json!({"uiLanguage":case[0],"language":case[1],"dictation":case[2],"dictationChosen":case[3]});
        let installed = case[4].as_array().context("installed")?;
        let result = models::suggested(false, &prefs, |id| {
            installed.iter().any(|item| item == id.as_str())
        });
        assert_eq!(case[5], result.as_str(), "{case}");
    }
    for case in resumes {
        let stored = Guide::from_value(&json!({"goal":case[0],"step":case[1],"welcome":true}));
        assert_eq!(
            case[3],
            Guide::resume_step(stored.step, case[2] == true).name(),
            "{case}"
        );
    }
    Ok(())
}

#[test]
fn onboarding_uses_the_chosen_interface_language_after_restart() -> Result<()> {
    for (lang, expected) in [
        (Language::Es, "cohereNano"),
        (Language::Pt, "cohereNano"),
        (Language::Zh, "cohereNano"),
    ] {
        let temp = tempfile::tempdir()?;
        let args = [
            format!("--user-data-dir={}", temp.path().display()),
            "--lang=ru".into(),
        ];
        let mut profile = crate::Profile::load_with_args(args.clone())?;
        profile.start_setup(Some(Goal::Combined), lang)?;
        drop(profile);
        let restored = crate::Profile::load_with_args(args)?;
        assert_eq!(restored.lang, lang);
        let prefs = restored.library.settings();
        assert_eq!(prefs["uiLanguage"], lang.code());
        assert_eq!(prefs["dictation"], expected);
        assert_eq!(
            models::suggested(false, prefs, |_| false).as_str(),
            expected
        );
        assert_eq!(
            models::suggested(true, prefs, |_| false).as_str(),
            "whisperTurbo"
        );
    }
    Ok(())
}

#[test]
fn setup_does_not_suggest_an_installed_model_outside_the_selected_languages() {
    let prefs = json!({
        "uiLanguage":"ru", "language":"zh",
        "dictation":"gigaam4", "meeting":"gigaam4"
    });
    let installed = |id| id == super::ModelId::Gigaam4;
    assert_eq!(
        models::suggested(false, &prefs, installed).as_str(),
        "cohereNano"
    );
    assert_eq!(
        models::suggested(true, &prefs, installed).as_str(),
        "whisperTurbo"
    );
}

#[test]
fn access_and_trial_data_do_not_leak_into_resume() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=ru".into(),
    ];
    let mut profile = crate::Profile::load_with_args(args.clone())?;
    ensure!(profile.phase == Phase::Welcome && profile.lang == Language::Ru);
    profile.initialize(json!({"onboarded":true, "modelsReviewed":true,"listen":false,"cliEnabled":false,"uiLanguage":"en"}),Language::En)?;
    let guide = Guide {
        goal: Some(Goal::Combined),
        step: Step::Trial,
        welcome: true,
        mic: Signal::Detected,
        system: Signal::Silent,
        trial: Some("private".to_owned()),
        ..Default::default()
    };
    guide.remember(&profile)?;
    drop(profile);
    let restored = crate::Profile::load_with_args(args)?;
    ensure!(restored.phase == Phase::Library && restored.lang == Language::En);
    let data: Value = serde_json::from_slice(&std::fs::read(temp.path().join("setupGuide.json"))?)?;
    assert_eq!(
        data,
        json!({"goal":"combined","step":"trial","welcome":true})
    );
    let restored_guide = Guide::load(&restored);
    assert_eq!(restored_guide.mic, Signal::Idle);
    assert_eq!(restored_guide.system, Signal::Idle);
    assert!(restored_guide.trial.is_none());
    Guide::default().remember(&restored)?;
    ensure!(!temp.path().join("setupGuide.json").exists());
    Ok(())
}

#[test]
#[cfg(target_os = "macos")]
fn microphone_gate_preserves_an_interrupted_model_step() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let args = [format!("--user-data-dir={}", temp.path().display())];
    let mut profile = crate::Profile::load_with_args(args.clone())?;
    profile.start_setup(Some(Goal::Combined), Language::En)?;
    let mut guide = Guide {
        goal: Some(Goal::Combined),
        step: Step::MicAccess,
        include_permission: true,
        resume_after_mic: Some(Step::MeetingModel),
        ..Default::default()
    };
    guide.remember(&profile)?;
    drop(profile);
    let restored = crate::Profile::load_with_args(args)?;
    assert_eq!(Guide::load(&restored).step, Step::MeetingModel);
    assert_eq!(guide.complete_microphone_permission(), Step::MeetingModel);
    assert!(!guide.include_permission && guide.resume_after_mic.is_none());
    Ok(())
}

#[test]
fn silent_probe_is_distinct_from_unavailable() {
    use resona_audio::capture::query::Probe;
    let input = || {
        Some(Probe {
            mic: true,
            mic_signal: false,
            system: true,
            system_signal: true,
        })
    };
    assert_eq!(Signal::from_probe(true, input().as_ref()), Signal::Silent);
    assert!(Signal::from_probe(true, input().as_ref()).ready());
    assert_eq!(
        Signal::from_probe(false, input().as_ref()),
        Signal::Detected
    );
    assert!(!Signal::from_probe(false, None).ready());
    let disconnected = Probe {
        mic: false,
        mic_signal: true,
        system: false,
        system_signal: false,
    };
    assert_eq!(
        Signal::from_probe(true, Some(&disconnected)),
        Signal::Missing
    );
}

#[test]
#[cfg(windows)]
fn reinstall_keeps_device_and_shortcuts_without_repeating_initial_setup() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
    ];
    let mut profile = crate::Profile::load_with_args(args.clone())?;
    profile.initialize(json!({"onboarded":true,"modelsReviewed":true,"listen":false,"cliEnabled":false,"micId":"wasapi-fixture","hotkey":"F8","handsFreeHotkey":"F9"}),Language::Ru)?;
    profile.remember_access(Language::Ru)?;
    profile
        .library
        .update_settings(json!({"micId":"outdated","hotkey":"F4","handsFreeHotkey":""}))?;
    drop(profile);
    let mut access = crate::Profile::load_with_args(args.clone())?;
    ensure!(access.phase == Phase::Guide(Goal::Access) && access.lang == Language::Ru);
    ensure!(
        access.library.settings()["micId"] == "wasapi-fixture"
            && access.library.settings()["hotkey"] == "F8"
            && access.library.settings()["handsFreeHotkey"] == "F9"
    );
    ensure!(Goal::Access.steps(false, false) == vec![Step::Mic, Step::Keys, Step::System]);
    access.initialize(json!({"modelsReviewed":true}), Language::Ru)?;
    drop(access);
    let next = crate::Profile::load_with_args(args)?;
    ensure!(next.phase == Phase::Library && next.library.settings()["micId"] == "wasapi-fixture");
    Ok(())
}
