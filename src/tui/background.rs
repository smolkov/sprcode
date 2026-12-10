//! The state of the background box (see `spec/tui-boxes.md`, "Background
//! commands"; RFC 0056): the commands of the attached session, the one
//! selected and all about it, and whether to ask again. `App` asks;
//! `view::background` draws it.

use crate::protocol::BackgroundInfo;
use crate::tools::jobs::{JobDetails, JobInfo};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackgroundBox {
    /// Running ones first, as they were started, then the ended ones, the
    /// newest first. `None` until the server answers.
    pub commands: Option<Vec<JobInfo>>,
    /// The id of the selected command.
    pub selected: Option<String>,
    /// All about the selected command, once the server said it.
    pub details: Option<JobDetails>,
    /// The server's clock at the last answer, for durations.
    pub now: u64,
    /// A request is on its way.
    pub asking: bool,
    /// Something changed what it shows: ask again at the next tick.
    pub stale: bool,
    /// A command to stop, once the user says yes: id and command.
    pub confirm: Option<(String, String)>,
    /// What the last stop, or a request that failed, answered; until the
    /// next key.
    pub notice: Option<String>,
}

impl BackgroundBox {
    /// Whether to ask at this tick: every time while a command runs, else
    /// after an event, but never twice at a time.
    pub fn due(&self) -> bool {
        !self.asking
            && (self.stale
                || match &self.commands {
                    None => true,
                    Some(commands) => commands.iter().any(|c| c.end.is_none()),
                })
    }

    /// Takes an answer. `true` when the selected command is not the one it
    /// tells about: ask for that one.
    pub fn set(&mut self, info: BackgroundInfo) -> bool {
        let (mut commands, mut ended): (Vec<JobInfo>, Vec<JobInfo>) =
            info.commands.into_iter().partition(|c| c.end.is_none());
        ended.reverse();
        commands.append(&mut ended);
        let kept = commands
            .iter()
            .any(|c| Some(&c.id) == self.selected.as_ref());
        if !kept {
            self.selected = commands.first().map(|c| c.id.clone());
            self.details = None;
        }
        self.commands = Some(commands);
        self.now = info.now;
        match info.details {
            Some(details) if Some(&details.info.id) == self.selected.as_ref() => {
                self.details = Some(details);
            }
            _ => {}
        }
        self.details.is_none() && self.selected.is_some()
    }

    /// The row of the selected command.
    pub fn row(&self) -> usize {
        self.commands
            .iter()
            .flatten()
            .position(|c| Some(&c.id) == self.selected.as_ref())
            .unwrap_or(0)
    }

    pub fn selected(&self) -> Option<&JobInfo> {
        self.commands.as_ref()?.get(self.row())
    }

    /// Moves the selection by `by`, stopping at the ends; `true` when it
    /// moved.
    pub fn step(&mut self, by: isize) -> bool {
        let commands = self.commands.as_deref().unwrap_or_default();
        let at = self
            .row()
            .saturating_add_signed(by)
            .min(commands.len().saturating_sub(1));
        let to = commands.get(at).map(|c| c.id.clone());
        if to == self.selected {
            return false;
        }
        self.selected = to;
        self.details = None;
        self.notice = None;
        true
    }
}
