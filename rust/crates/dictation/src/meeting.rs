use crate::{Error, Result};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeetingAction {
    Start,
    Pause,
    Stop,
}
const ACTIONS: [MeetingAction; 3] = [
    MeetingAction::Start,
    MeetingAction::Pause,
    MeetingAction::Stop,
];
type Bindings = [Option<HotKey>; 3];

pub(super) fn allowed(key: &str) -> bool {
    matches!(key.as_bytes(), [b'A'..=b'Z' | b'0'..=b'9'])
        || matches!(
            key,
            "Space" | "F1" | "F2" | "F3" | "F4" | "F5" | "F6" | "F7" | "F11" | "F12"
        )
}

fn parse(keys: [&str; 3]) -> Result<Bindings> {
    let mut result = [None; 3];
    for (index, key) in keys.into_iter().enumerate() {
        if key.is_empty() {
            continue;
        }
        let mut parts = key.split('+').collect::<Vec<_>>();
        let main = parts.pop().ok_or(Error::Shortcut)?;
        if !(1..=4).contains(&parts.len())
            || !allowed(main)
            || parts
                .iter()
                .any(|m| !matches!(*m, "Control" | "Alt" | "Command" | "Shift"))
        {
            return Err(Error::Shortcut);
        }
        let shortcut = key.parse::<HotKey>().map_err(|_| Error::Shortcut)?;
        if result.contains(&Some(shortcut)) {
            return Err(Error::Conflict);
        }
        result[index] = Some(shortcut);
    }
    Ok(result)
}

trait Registry {
    fn add(&mut self, key: HotKey) -> bool;
    fn remove(&mut self, key: HotKey);
}

#[derive(Default)]
struct Native(Option<GlobalHotKeyManager>);

impl Registry for Native {
    fn add(&mut self, key: HotKey) -> bool {
        if self.0.is_none() {
            self.0 = GlobalHotKeyManager::new().ok();
        }
        self.0
            .as_ref()
            .is_some_and(|manager| manager.register(key).is_ok())
    }
    fn remove(&mut self, key: HotKey) {
        if let Some(manager) = &self.0 {
            let _ = manager.unregister(key);
        }
    }
}

#[derive(Default)]
struct Registration<R: Registry> {
    registry: R,
    installed: Bindings,
}

impl<R: Registry> Registration<R> {
    fn clear(&mut self) {
        for key in std::mem::take(&mut self.installed).into_iter().flatten() {
            self.registry.remove(key);
        }
    }

    fn apply(&mut self, target: Bindings) -> Result<()> {
        if self.installed == target {
            return Ok(());
        }
        let previous = self.installed;
        self.clear();
        for (index, candidate) in target.into_iter().enumerate() {
            let Some(key) = candidate else { continue };
            if self.registry.add(key) {
                self.installed[index] = Some(key);
            } else {
                self.clear();
                for (i, old) in previous.into_iter().enumerate() {
                    if let Some(hotkey) = old
                        && self.registry.add(hotkey)
                    {
                        self.installed[i] = Some(hotkey);
                    }
                }
                return Err(Error::Unavailable(key.to_string()));
            }
        }
        Ok(())
    }

    fn action(&self, event: GlobalHotKeyEvent) -> Option<MeetingAction> {
        if event.state != HotKeyState::Pressed {
            return None;
        }
        self.installed
            .iter()
            .position(|key| key.is_some_and(|key| key.id() == event.id))
            .map(|index| ACTIONS[index])
    }
}

impl<R: Registry> Drop for Registration<R> {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Keep a single instance on the desktop event-loop thread. No OS registration
/// is made until a non-empty active configuration is applied.
#[derive(Default)]
pub struct MeetingKeys {
    registration: Registration<Native>,
    desired: Bindings,
    reserved: bool,
    editing: bool,
}

impl MeetingKeys {
    /// Pass start, pause and stop, in that order. Empty shortcuts are unbound.
    pub fn configure(&mut self, active: bool, shortcuts: [&str; 3]) -> Result<()> {
        let next = if active { parse(shortcuts)? } else { [None; 3] };
        if !self.editing && !self.reserved {
            self.registration.apply(next)?;
        }
        self.desired = next;
        Ok(())
    }

    pub fn reserve(&mut self, active: bool) -> Result<()> {
        if active {
            self.editing = false;
        }
        self.switch(active, self.editing)
    }

    pub fn capture(&mut self, active: bool) -> Result<()> {
        self.switch(self.reserved, active)
    }

    fn switch(&mut self, reserved: bool, editing: bool) -> Result<()> {
        let target = if reserved || editing {
            [None; 3]
        } else {
            self.desired
        };
        self.registration.apply(target)?;
        self.reserved = reserved;
        self.editing = editing;
        Ok(())
    }

    pub fn poll(&self) -> Vec<MeetingAction> {
        if self.registration.registry.0.is_none() {
            return Vec::new();
        }
        GlobalHotKeyEvent::receiver()
            .try_iter()
            .filter_map(|event| self.registration.action(event))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[derive(Default)]
    struct Fake {
        registered: HashSet<HotKey>,
        taken: Option<HotKey>,
    }
    impl Registry for Fake {
        fn add(&mut self, key: HotKey) -> bool {
            self.taken != Some(key) && self.registered.insert(key)
        }
        fn remove(&mut self, key: HotKey) {
            assert!(self.registered.remove(&key));
        }
    }

    #[test]
    fn registration_rolls_back_after_conflict_and_ignores_releases() {
        let mut keys = Registration::<Fake>::default();
        let original = parse(["Control+J", "Alt+F1", ""]).unwrap();
        keys.apply(original).unwrap();
        let next = parse(["Control+K", "Alt+F2", "Control+Alt+9"]).unwrap();
        keys.registry.taken = next[2];
        assert!(matches!(keys.apply(next), Err(Error::Unavailable(_))));
        assert_eq!(keys.installed, original);
        assert_eq!(
            keys.registry.registered,
            original.into_iter().flatten().collect()
        );
        let id = original[1].unwrap().id();
        let event = |state| GlobalHotKeyEvent { id, state };
        assert_eq!(
            keys.action(event(HotKeyState::Pressed)),
            Some(MeetingAction::Pause)
        );
        assert_eq!(keys.action(event(HotKeyState::Released)), None);
        keys.clear();
        assert_eq!(keys.action(event(HotKeyState::Pressed)), None);
    }

    #[test]
    fn meeting_shortcuts_reserve_the_dictation_function_keys() {
        for key in [
            "Control+F8",
            "Control+F9",
            "Alt+F10",
            "Alt+KeyD",
            "J",
            "Control+Enter",
        ] {
            assert!(matches!(parse([key, "", ""]), Err(Error::Shortcut)));
        }
        assert!(matches!(
            parse(["Control+Alt+D", "Alt+Control+D", ""]),
            Err(Error::Conflict)
        ));
        assert!(parse(["Control+F11", "Command+F12", "Control+Alt+Space"]).is_ok());
    }
}
