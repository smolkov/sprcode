//! The background box in the TUI (see `spec/tui-boxes.md`, "Background
//! commands"; RFC 0056): opening it, asking the server, its keys.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::protocol::{Payload, Request};
use crate::tui::background::BackgroundBox;

use super::{App, Effect};

impl App {
    /// How many background commands of the session run, from the last
    /// `list`.
    pub fn background_running(&self) -> usize {
        self.sessions
            .iter()
            .find(|s| s.id == self.session.id)
            .unwrap_or(&self.session)
            .background_running
    }

    /// `/background`, or a click in the status row: the box opens at once and fills with the answer.
    pub(super) fn open_background(&mut self) -> Vec<Effect> {
        self.background_box = Some(BackgroundBox::default());
        self.background_asks()
    }

    /// The request the box needs now, if it is due.
    pub(super) fn background_asks(&mut self) -> Vec<Effect> {
        match &self.background_box {
            Some(open) if open.due() => self.ask_background(),
            _ => Vec::new(),
        }
    }

    /// Asks for the commands and the selected one.
    fn ask_background(&mut self) -> Vec<Effect> {
        let Some(open) = &mut self.background_box else {
            return Vec::new();
        };
        open.asking = true;
        open.stale = false;
        vec![Effect::Request(Request::Background {
            session: self.session.name.clone(),
            id: open.selected.clone(),
            full: false,
        })]
    }

    /// The answer to a `background` request.
    pub(super) fn background_answer(
        &mut self,
        result: Result<Payload, String>,
        lost: bool,
    ) -> Vec<Effect> {
        let Some(open) = &mut self.background_box else {
            return Vec::new();
        };
        open.asking = false;
        match result {
            Ok(Payload::Background(info)) => {
                if open.set(*info) {
                    return self.ask_background();
                }
            }
            // A first answer that fails closes the box.
            Err(message) if open.commands.is_none() => {
                self.background_box = None;
                if !lost {
                    self.conversation.error(message);
                }
            }
            Err(message) if !lost => open.notice = Some(message),
            _ => {}
        }
        Vec::new()
    }

    /// A key while the box is open.
    pub(super) fn background_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        let mut effects = vec![Effect::Redraw];
        let Some(open) = &mut self.background_box else {
            return effects;
        };
        let moved = match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.background_box = None;
                false
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.background_box = None;
                false
            }
            KeyCode::Up => open.step(-1),
            KeyCode::Down => open.step(1),
            KeyCode::Home => open.step(isize::MIN),
            KeyCode::End => open.step(isize::MAX),
            _ => false,
        };
        if moved {
            effects.extend(self.ask_background());
        }
        effects
    }
}
