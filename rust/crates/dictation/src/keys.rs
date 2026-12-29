use crate::{
    DeliveryId, Error, Event, Insertion, InsertionIssue, Issue, PLATFORM, Result, Target,
    worker::Worker,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    path::PathBuf,
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Bindings {
    hold: (i16, u8),
    hands_free: (i16, u8),
}

struct Capture {
    session: u32,
    deadline: Instant,
}

/// Poll on the UI event loop. Construction and configuration with listening
/// disabled never start a helper. A capture must be canceled on focus loss.
pub struct Keys {
    helper: PathBuf,
    worker: Option<Worker>,
    bindings: Option<Bindings>,
    capture: Option<Capture>,
    serial: u32,
    pending: Vec<Event>,
    reserved: bool,
    ready: bool,
    issue: Option<Issue>,
}

impl Keys {
    pub fn new(helper: PathBuf) -> Self {
        Self {
            helper,
            worker: None,
            bindings: None,
            capture: None,
            serial: 0,
            pending: Vec::new(),
            reserved: false,
            ready: false,
            issue: None,
        }
    }

    pub fn ready(&self) -> bool {
        self.ready
    }
    pub fn issue(&self) -> Option<Issue> {
        self.issue
    }

    fn send(&self, line: String) -> Result<()> {
        self.worker
            .as_ref()
            .ok_or(Error::Helper)?
            .send(Zeroizing::new(line), false)
    }

    fn close(&mut self) {
        self.worker = None;
        self.ready = false;
    }

    pub fn stop(&mut self) {
        self.bindings = None;
        self.cancel_capture();
        self.close();
    }

    /// The stable instance takes priority over Test. Retain the requested
    /// bindings for when stable exits, invalidating all old insertion targets.
    pub fn reserve(&mut self, active: bool) -> Result<()> {
        if self.reserved == active {
            return Ok(());
        }
        self.reserved = active;
        if active {
            self.cancel_capture();
            self.close();
            return Ok(());
        }
        self.reconcile(true)
    }

    pub fn configure(&mut self, active: bool, hold: &str, hands_free: &str) -> Result<()> {
        let next = if active {
            let hold = PLATFORM.native(hold).ok_or(Error::Shortcut)?;
            let hands_free = PLATFORM.native(hands_free).ok_or(Error::Shortcut)?;
            if hold == hands_free {
                return Err(Error::Conflict);
            }
            Some(Bindings { hold, hands_free })
        } else {
            None
        };
        let changed = self.bindings != next;
        if next.is_none() && changed && !self.reserved && self.capture.is_none() {
            self.pending.push(Event::Cancel);
        }
        self.bindings = next;
        self.reconcile(changed)
    }

    fn reconcile(&mut self, changed: bool) -> Result<()> {
        if self.reserved || (self.bindings.is_none() && self.capture.is_none()) {
            self.close();
            return Ok(());
        }
        if self.worker.is_none() {
            match Worker::spawn(&self.helper) {
                Ok(worker) => {
                    self.issue = None;
                    self.worker = Some(worker);
                }
                Err(err) => {
                    self.issue = Some(Issue::Failed);
                    self.pending.push(Event::Denied(Issue::Failed));
                    self.finish_capture(None);
                    return Err(err);
                }
            }
        } else if !changed {
            return Ok(());
        }
        let line = match self.bindings {
            Some(Bindings {
                hold: (a, b),
                hands_free: (c, d),
            }) => format!("listen {a} {b} {c} {d}\n"),
            None => "listen off\n".into(),
        };
        if let Err(error) = self.send(line) {
            self.lost();
            return Err(error);
        }
        Ok(())
    }

    pub fn capture(&mut self) -> Result<()> {
        if self.reserved {
            return Err(Error::Helper);
        }
        self.cancel_capture();
        self.serial = self.serial % (i32::MAX as u32) + 1;
        self.capture = Some(Capture {
            session: self.serial,
            deadline: Instant::now() + Duration::from_secs(20),
        });
        self.reconcile(false)?;
        if let Err(error) = self.send(format!("capture {} {}\n", self.serial, std::process::id())) {
            self.lost();
            return Err(error);
        }
        Ok(())
    }

    pub fn cancel_capture(&mut self) {
        if self.capture.is_some() {
            if self.send("capture off\n".into()).is_err() {
                self.lost();
                return;
            }
            self.finish_capture(None);
        }
    }

    fn finish_capture(&mut self, result: Option<String>) {
        if self.capture.take().is_none() {
            return;
        }
        self.pending.push(Event::Captured(result));
        if self.bindings.is_none() {
            self.close();
        }
    }

    fn lost(&mut self) {
        if self.ready || self.issue.is_none() {
            self.issue = Some(Issue::Failed);
        }
        self.finish_capture(None);
        self.close();
        self.pending.push(Event::Closed);
    }

    fn handle(&mut self, line: &str) {
        let Some(worker) = &self.worker else { return };
        let parts: Vec<_> = line.split_ascii_whitespace().collect();
        let event = match parts.as_slice() {
            ["ready"] => {
                self.ready = true;
                self.issue = None;
                Event::Ready
            }
            ["denied", reason] => {
                let issue = match *reason {
                    "accessibility" => Issue::Accessibility,
                    "input" => Issue::Input,
                    _ => Issue::Failed,
                };
                self.ready = false;
                self.issue = Some(issue);
                self.finish_capture(None);
                Event::Denied(issue)
            }
            ["down" | "toggle" | "up", number]
                if self.ready && self.bindings.is_some() && self.capture.is_none() =>
            {
                let Some(id) = number.parse::<u32>().ok().filter(|n| *n > 0) else {
                    return;
                };
                let target = Target {
                    generation: worker.generation,
                    id,
                };
                match parts[0] {
                    "toggle" => Event::Toggle(target),
                    "up" => Event::Up(Some(target)),
                    _ => Event::Down(target),
                }
            }
            ["up"] => Event::Up(None),
            ["cancel"] => Event::Cancel,
            ["miss"] | ["miss", "focus"] => Event::Miss(InsertionIssue::Focus),
            ["miss", "modifier"] => Event::Miss(InsertionIssue::Modifier),
            ["miss", "clipboard"] => Event::Miss(InsertionIssue::Clipboard),
            ["miss", "delivery"] => Event::Miss(InsertionIssue::Delivery),
            ["delivery", number, status] => {
                let Some(id) = number.parse::<u32>().ok().filter(|n| *n > 0) else {
                    return;
                };
                let result = match *status {
                    "sent" => Ok(()),
                    "focus" => Err(InsertionIssue::Focus),
                    "clipboard" => Err(InsertionIssue::Clipboard),
                    "modifier" => Err(InsertionIssue::Modifier),
                    "delivery" => Err(InsertionIssue::Delivery),
                    _ => return,
                };
                Event::Delivery(
                    DeliveryId {
                        generation: worker.generation,
                        id,
                    },
                    result,
                )
            }
            ["shortcut", serial, rest @ ..] => {
                if self
                    .capture
                    .as_ref()
                    .is_some_and(|c| serial.parse().ok() == Some(c.session))
                {
                    let result = match rest {
                        [code, mask] => code
                            .parse()
                            .ok()
                            .zip(mask.parse().ok())
                            .and_then(|(code, mask)| PLATFORM.shortcut(code, mask)),
                        _ => None,
                    };
                    self.finish_capture(result);
                }
                return;
            }
            _ => return,
        };
        self.pending.push(event);
    }

    pub fn poll(&mut self) -> Vec<Event> {
        if self
            .capture
            .as_ref()
            .is_some_and(|c| c.deadline <= Instant::now())
        {
            self.cancel_capture();
        }
        for _ in 0..64 {
            let Some(worker) = &self.worker else { break };
            match worker.rx.try_recv() {
                Ok(line) => self.handle(&line),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.lost();
                    break;
                }
            }
        }
        std::mem::take(&mut self.pending)
    }

    /// Confirm a click on our non-activating Stop button. The helper witnessed
    /// the mouse event and keeps the editor that was focused at that instant.
    pub fn overlay_stop(&self, target: &Target) -> Result<()> {
        if !self.ready
            || self.reserved
            || self.worker.as_ref().map(|w| w.generation) != Some(target.generation)
        {
            return Err(Error::Miss);
        }
        self.send(format!("overlay {} {}\n", target.id, std::process::id()))
    }

    /// Send only to the same helper that witnessed the shortcut. Its worker
    /// checks foreground process and focused field before insertion and owns
    /// the conditional clipboard restore. Windows reports dispatch separately
    /// in Event::Delivery. Legacy helpers can still return Event::Miss.
    pub fn insert(&self, target: Target, mode: Insertion, text: &str) -> Result<DeliveryId> {
        let worker = self.worker.as_ref().ok_or(Error::Miss)?;
        if !self.ready
            || self.reserved
            || worker.generation != target.generation
            || text.is_empty()
            || text.contains('\0')
        {
            return Err(Error::Miss);
        }
        let mode = match mode {
            Insertion::Instant => "instant",
            Insertion::Animated => "animated",
        };
        let mut line = Zeroizing::new(format!("{} {mode} ", target.id));
        STANDARD.encode_string(text, &mut line);
        line.push('\n');
        worker.send(line, true)?;
        Ok(DeliveryId {
            generation: target.generation,
            id: target.id,
        })
    }
}

/// A hold can be promoted to hands-free. Once hands-free, either shortcut
/// stops the current capture. Manual starts have no insertion target.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Start { target: Target, hands_free: bool },
    HandsFree,
    Stop(Option<Target>),
    Ignore,
    Status(Event),
}

impl Event {
    pub fn action(self, current_hands_free: Option<bool>) -> Action {
        match (self, current_hands_free) {
            (Event::Down(target), None) => Action::Start {
                target,
                hands_free: false,
            },
            (Event::Toggle(target), None) => Action::Start {
                target,
                hands_free: true,
            },
            (Event::Down(target) | Event::Toggle(target), Some(true)) => Action::Stop(Some(target)),
            (Event::Toggle(_), Some(false)) => Action::HandsFree,
            (Event::Up(target), Some(false)) => Action::Stop(target),
            (Event::Cancel | Event::Closed, Some(_)) => Action::Stop(None),
            (Event::Up(_) | Event::Down(_) | Event::Cancel, _) => Action::Ignore,
            (event, _) => Action::Status(event),
        }
    }
}
