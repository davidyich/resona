use super::*;
use resona_audio::capture::query::{Microphone, Probe};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Welcome,
    Guide(Goal),
    Models,
    Library,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Dictation,
    Combined,
    Meeting,
    Access,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    MicAccess,
    #[default]
    Mic,
    Keys,
    System,
    Model,
    MeetingModel,
    Trial,
}
use Step::*;

impl Goal {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Dictation => "dictation",
            Self::Combined => "combined",
            Self::Meeting => "meeting",
            Self::Access => "access",
        }
    }
    pub(super) fn steps(self, include_permission: bool, reserved: bool) -> Vec<Step> {
        let mut path = vec![];
        if include_permission {
            path.push(MicAccess);
        }
        path.push(Mic);
        if self == Goal::Meeting {
            path.push(System);
            return path;
        }
        if !reserved {
            path.push(Keys);
        }
        if self != Goal::Dictation {
            path.push(System);
        }
        if self != Goal::Access {
            path.push(Model);
            if self == Goal::Combined {
                path.push(MeetingModel);
            }
            path.push(Trial);
        }
        path
    }
}

impl Step {
    pub(super) fn name(self) -> &'static str {
        match self {
            MicAccess => "micAccess",
            Mic => "mic",
            Keys => "keys",
            System => "system",
            Model => "model",
            MeetingModel => "meetingModel",
            Trial => "trial",
        }
    }
}

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Signal {
    #[default]
    Idle,
    Checking,
    Missing,
    Silent,
    Detected,
}
impl Signal {
    pub(super) fn from_probe(mic: bool, result: Option<&Probe>) -> Self {
        let Some(probe) = result else {
            return Self::Missing;
        };
        let (ready, signal) = if mic {
            (probe.mic, probe.mic_signal)
        } else {
            (probe.system, probe.system_signal)
        };
        if !ready {
            Self::Missing
        } else if signal {
            Self::Detected
        } else {
            Self::Silent
        }
    }
    pub(super) fn ready(self) -> bool {
        matches!(self, Self::Silent | Self::Detected)
    }
}

#[derive(Default)]
pub struct Guide {
    pub(super) access: access::Access,
    pub(super) goal: Option<Goal>,
    pub(super) step: Step,
    #[cfg(target_os = "macos")]
    pub(super) resume_after_mic: Option<Step>,
    pub(super) welcome: bool,
    pub(super) include_permission: bool,
    pub(super) mic: Signal,
    pub(super) system: Signal,
    pub(super) microphones: Vec<Microphone>,
    #[cfg(all(test, not(target_os = "macos")))]
    pub(super) observed_pane: Option<&'static str>,
    #[cfg(all(test, windows))]
    pub(super) trial_keys_ready: bool,
    pub(super) menu: Option<Menu>,
    pub(super) picker_focus: [std::cell::OnceCell<FocusHandle>; 3],
    pub(super) picker_cursor: crate::picker::Cursor,
    pub(super) trial: Option<String>,
    pub(super) plan: Plan,
    pub(super) serial: u64,
}

impl Guide {
    pub(super) fn close_picker(&mut self) {
        self.menu = None;
        self.picker_cursor.reset(0);
    }

    fn location(profile: &crate::Profile) -> PathBuf {
        profile.path().join(if profile.using_original() {
            "setupGuide.original.json"
        } else {
            "setupGuide.json"
        })
    }

    pub fn load(profile: &crate::Profile) -> Self {
        if profile.phase != Phase::Library {
            return Self::default();
        }
        let Some(data) = std::fs::read(Self::location(profile))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        else {
            return Self::default();
        };
        Self::from_value(&data)
    }

    pub(super) fn from_value(data: &Value) -> Self {
        let goal = match data["goal"].as_str() {
            Some("meeting") => Goal::Meeting,
            Some("dictation") => Goal::Dictation,
            Some("combined") => Goal::Combined,
            _ => return Self::default(),
        };
        let step = goal
            .steps(cfg!(target_os = "macos"), false)
            .into_iter()
            .find(|step| data["step"] == step.name())
            .unwrap_or(Mic);
        Self {
            goal: Some(goal),
            step,
            welcome: data["welcome"] == true,
            ..Self::default()
        }
    }

    pub(super) fn resume_step(step: Step, installed: bool) -> Step {
        if step == Trial && !installed {
            Model
        } else {
            step
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn complete_microphone_permission(&mut self) -> Step {
        self.include_permission = false;
        self.resume_after_mic.take().unwrap_or(Mic)
    }

    pub(super) fn remember(&self, profile: &crate::Profile) -> anyhow::Result<()> {
        let path = Self::location(profile);
        match self.goal {
            Some(Goal::Access) => (),
            Some(goal) => {
                #[cfg(target_os = "macos")]
                let step = self.resume_after_mic.unwrap_or(self.step);
                #[cfg(not(target_os = "macos"))]
                let step = self.step;
                let mut file = tempfile::NamedTempFile::new_in(profile.path())?;
                serde_json::to_writer(
                    &mut file,
                    &json!({"goal":goal.name(),"step":step.name(),"welcome":self.welcome}),
                )?;
                file.persist(path)?;
            }
            None if path.try_exists()? => std::fs::remove_file(path)?,
            None => (),
        }
        Ok(())
    }

    pub(super) fn pending(&self) -> bool {
        self.access.checking
            || self.access.requesting
            || self.mic == Signal::Checking
            || self.system == Signal::Checking
            || self.plan.pending.is_some()
    }
}

impl Resona {
    pub(crate) fn resume_setup(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        self.prime_audio_access(cx);
        match self.phase {
            Phase::Library if self.guide.goal.is_some() => self.enter_guide(
                self.guide.goal.unwrap(),
                self.guide.step,
                self.guide.welcome,
                cx,
            ),
            Phase::Guide(goal) => self.enter_guide(goal, Mic, goal == Goal::Access, cx),
            Phase::Models => self.open_model_setup(cx),
            _ => (),
        }
    }

    pub(crate) fn escape_setup(&mut self, cx: &mut Context<Self>) -> bool {
        if self.languages || self.error.is_some() {
            return false;
        }
        if self.guide.menu.is_some() {
            self.guide.close_picker();
            cx.notify();
            return true;
        }
        #[cfg(target_os = "macos")]
        if self.mac_clear_repair() {
            cx.notify();
            return true;
        }
        if !matches!(self.phase, Phase::Guide(_)) {
            return false;
        }
        self.dismiss_guide(cx);
        true
    }

    pub(super) fn remember_guide(&mut self) {
        let result = if self.guide.goal == Some(Goal::Access) {
            self.profile.remember_access(self.lang)
        } else {
            self.guide.remember(&self.profile)
        };
        if let Err(error) = result {
            self.error = Some(error.to_string());
        }
    }

    pub(super) fn begin(&mut self, goal: Option<Goal>, cx: &mut Context<Self>) {
        if let Err(error) = self.profile.start_setup(goal, self.lang) {
            self.error = Some(error.to_string());
        } else {
            self.languages = false;
            self.page = if goal == Some(Goal::Dictation) {
                crate::Page::Dictations
            } else {
                crate::Page::Library
            };
            if let Some(goal) = goal {
                self.enter_guide(goal, Mic, true, cx);
            } else {
                self.dismiss_guide(cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn start_guide(&mut self, goal: Goal, cx: &mut Context<Self>) {
        self.enter_guide(goal, Mic, false, cx);
    }

    fn enter_guide(&mut self, goal: Goal, mut step: Step, welcome: bool, cx: &mut Context<Self>) {
        if welcome && goal == Goal::Dictation {
            self.page = crate::Page::Dictations;
        }
        self.phase = Phase::Guide(goal);
        self.guide = Guide {
            goal: Some(goal),
            welcome,
            serial: self.guide.serial + 1,
            ..Guide::default()
        };
        self.refresh_models();
        self.refresh_dictation(cx);
        step = Guide::resume_step(
            step,
            self.installed(crate::speech::selected(
                self.profile.library.settings(),
                Kind::Dictation,
            )),
        );
        let path = goal.steps(cfg!(target_os = "macos"), self.shortcuts_reserved());
        if !path.contains(&step) {
            let microphone = usize::from(cfg!(target_os = "macos"));
            step = if step == Keys {
                path[microphone + 1]
            } else {
                Mic
            };
        }
        #[cfg(target_os = "macos")]
        if self.mac_permissions_enabled()
            && (step == MicAccess || goal != Goal::Meeting || step == Mic)
        {
            self.guide.include_permission = true;
            self.guide.resume_after_mic = Some(if step == MicAccess { Mic } else { step });
            self.open_step(MicAccess, cx);
            return;
        }
        if step == MicAccess {
            step = Mic;
        }
        self.open_step(step, cx);
    }

    pub(super) fn open_step(&mut self, step: Step, cx: &mut Context<Self>) {
        self.end_key_capture(cx);
        self.guide.step = step;
        self.guide.close_picker();
        #[cfg(target_os = "macos")]
        self.mac_clear_repair();
        self.guide.trial = None;
        self.guide.serial += 1;
        self.guide.plan = Plan::default();
        #[cfg(target_os = "macos")]
        if step != MicAccess {
            self.guide.resume_after_mic = None;
        }
        match step {
            Mic => self.list_microphones(cx),
            #[cfg(target_os = "macos")]
            MicAccess | System | Keys => self.refresh_access_on_focus(cx),
            Model | MeetingModel => self.prepare_model(step == MeetingModel),
            _ => (),
        }
        self.remember_guide();
        cx.notify();
    }

    pub(super) fn steps(&self, goal: Goal) -> (Vec<Step>, usize) {
        let path = goal.steps(self.guide.include_permission, self.shortcuts_reserved());
        let index = path
            .iter()
            .position(|s| *s == self.guide.step)
            .unwrap_or_else(|| {
                let mic = usize::from(self.guide.include_permission);
                if self.guide.step == Keys {
                    mic + 1
                } else {
                    mic
                }
            });
        (path, index)
    }

    pub(super) fn advance_guide(&mut self, cx: &mut Context<Self>) {
        let Phase::Guide(goal) = self.phase else {
            return;
        };
        let (steps, index) = self.steps(goal);
        if let Some(next) = steps.get(index + 1) {
            self.open_step(*next, cx);
        } else {
            self.dismiss_guide(cx);
        }
    }

    pub(super) fn back_guide(&mut self, cx: &mut Context<Self>) {
        let Phase::Guide(goal) = self.phase else {
            return;
        };
        if self.guide.pending() || self.is_dictating() {
            return;
        }
        let (steps, index) = self.steps(goal);
        if index > 0 {
            self.open_step(steps[index - 1], cx);
        } else {
            self.guide.goal = None;
            self.remember_guide();
            self.phase = if self.guide.welcome {
                Phase::Welcome
            } else {
                Phase::Library
            };
            self.guide = Guide {
                serial: self.guide.serial + 1,
                ..Default::default()
            };
            cx.notify();
        }
    }

    pub(super) fn dismiss_guide(&mut self, cx: &mut Context<Self>) {
        self.end_key_capture(cx);
        if let Some(id) = &self.guide.trial
            && self.live_dictation_id() == Some(id.as_str())
        {
            self.stop_dictation();
        }
        let access = self.guide.goal == Some(Goal::Access);
        if access
            && let Err(error) = self.profile.initialize(
                json!({"onboarded":true,"modelsReviewed":false,"uiLanguage":self.lang.code()}),
                self.lang,
            )
        {
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        self.guide = Guide {
            serial: self.guide.serial + 1,
            ..Default::default()
        };
        self.remember_guide();
        if access {
            self.open_model_setup(cx);
        } else {
            self.phase = Phase::Library;
            #[cfg(target_os = "macos")]
            self.prime_audio_access(cx);
        }
        cx.notify();
    }
}

impl crate::Profile {
    pub(crate) fn start_setup(&mut self, goal: Option<Goal>, lang: Language) -> anyhow::Result<()> {
        let mut settings = match goal {
            Some(Goal::Dictation) => json!({"meetingsEnabled":false,"voiceNotesEnabled":false,
                "showDictations":true,"showVocabulary":false,"showCalendar":false,
                "showTasks":false,"showObjects":false,"assistantEnabled":false,"cliEnabled":false}),
            Some(Goal::Combined) => json!({"meetingsEnabled":true,"voiceNotesEnabled":true}),
            _ => json!({}),
        };
        settings["onboarded"] = true.into();
        settings["modelsReviewed"] = true.into();
        settings["uiLanguage"] = lang.code().into();
        self.initialize(settings, lang)?;
        self.phase = Phase::Library;
        Guide {
            goal,
            welcome: true,
            ..Default::default()
        }
        .remember(self)
    }
}
