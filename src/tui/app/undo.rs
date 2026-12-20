//! `/undo [N]` in the TUI (see `spec/tui-boxes.md`, "Undo"; RFC 0045): the
//! plan in a box, applying it, and the message back in the input.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::events::SessionEvent;
use crate::protocol::{Payload, Request, UndoPlan, Upload};

use super::{App, Effect};

/// The plan shown before anything is undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoBox {
    pub plan: UndoPlan,
    /// `undo_apply` is on its way.
    pub applying: bool,
    /// The first row shown, when the plan is longer than the box.
    pub top: usize,
}

impl App {
    /// `/undo [N]`: asks for the plan; `None` for a wrong argument.
    pub(super) fn undo_command(&mut self, argument: &str) -> Option<Vec<Effect>> {
        let turns = match argument {
            "" => 1,
            n => n.parse::<u64>().ok().filter(|n| *n > 0)?,
        };
        Some(vec![Effect::Request(Request::UndoPlan {
            session: self.session.name.clone(),
            turns,
        })])
    }

    /// The answer to `undo_plan` or `undo_apply`.
    pub(super) fn undo_answer(&mut self, result: Result<Payload, String>, lost: bool) {
        match result {
            Ok(Payload::UndoPlan(plan)) => {
                // A question that opened meanwhile goes first.
                if self.prompt.is_none() {
                    self.undo_box = Some(UndoBox {
                        plan: *plan,
                        applying: false,
                        top: 0,
                    });
                }
            }
            Ok(Payload::Undone { text, images, .. }) => {
                self.undo_box = None;
                self.take_back(text, &images);
            }
            Err(message) => {
                self.undo_box = None;
                if !lost {
                    self.conversation.error(message);
                }
            }
            Ok(_) => {}
        }
    }

    /// Puts the undone message into the input, or into the message history
    /// when something is there.
    fn take_back(&mut self, text: String, images: &[Upload]) {
        let images: Vec<_> = images.iter().filter_map(|i| i.image().ok()).collect();
        if !images.is_empty() {
            self.sent_images.push((text.clone(), images));
        }
        if self.editor.is_empty() {
            self.editor.set_text(&text);
            self.adopt_sent_images();
        } else {
            self.conversation.recalled.push(text);
            self.conversation
                .notice("the undone message is in the message history (Up)");
        }
    }

    /// An `undone` event: the entries of those turns go.
    pub(super) fn undone(&mut self, event: &SessionEvent) {
        let SessionEvent::Undone {
            turns,
            context_tokens,
            ..
        } = event
        else {
            return;
        };
        self.conversation
            .drop_turns(usize::try_from(*turns).unwrap_or(usize::MAX));
        let last = self.conversation.entries.len().checked_sub(1);
        self.selected = self.selected.and_then(|s| last.map(|last| s.min(last)));
        self.reveal = None;
        self.details = None;
        self.clear_selection();
        self.context_tokens = *context_tokens;
        self.context_estimated = false;
        (self.requests, self.tool_calls) = (0, 0);
        self.conversation.notice(crate::events::undone_text(*turns));
    }

    /// A key while the box is open.
    pub(super) fn undo_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        let mut effects = vec![Effect::Redraw];
        let Some(open) = &mut self.undo_box else {
            return effects;
        };
        let interrupt =
            key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Enter if !open.applying => {
                open.applying = true;
                effects.push(Effect::Request(Request::UndoApply {
                    session: self.session.name.clone(),
                    plan: open.plan.id.clone(),
                }));
            }
            KeyCode::Esc | KeyCode::Char('q') => self.undo_box = None,
            _ if interrupt => self.undo_box = None,
            KeyCode::Up => open.top = open.top.saturating_sub(1),
            // The drawing stops it at the end.
            KeyCode::Down => open.top = open.top.saturating_add(1).min(MOST_TOP),
            _ => {}
        }
        effects
    }
}

/// More rows than a plan has.
const MOST_TOP: usize = 100_000;
