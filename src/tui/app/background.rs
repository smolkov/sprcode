//! The background box in the TUI (see `spec/tui-boxes.md`, "Background
//! commands"; RFC 0056): opening it, asking the server, its keys.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::protocol::{Payload, Request};
use crate::tools::jobs::JobDetails;
use crate::tui::background::BackgroundBox;
use crate::tui::details::Details;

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

    /// All the kept output of a command, as `Enter` asked: in the details
    /// view, from its end.
    pub(super) fn background_output(&mut self, result: Result<Payload, String>, lost: bool) {
        let Some(open) = &mut self.background_box else {
            return;
        };
        match result {
            Ok(Payload::Background(info)) => match info.details {
                Some(details) => {
                    let view = self.output_view(&details);
                    self.clear_selection();
                    self.details = Some(view);
                }
                None => open.notice = Some("the command is not kept any more".to_owned()),
            },
            Err(message) if !lost => open.notice = Some(message),
            _ => {}
        }
    }

    fn output_view(&self, details: &JobDetails) -> Details {
        let look = &self.settings.look;
        let (styles, rule) = (&look.styles, look.symbols.rule);
        let info = &details.info;
        let state = match info.end {
            None => "running".to_owned(),
            Some(end) => end.text(),
        };
        let command = info.command.lines().next().unwrap_or_default();
        let title = format!("{} {command} {rule} {state}", info.id);
        let mut lines: Vec<_> = info
            .command
            .lines()
            .map(|line| vec![(line.to_owned(), styles.code)])
            .collect();
        lines.push(vec![(format!("in {}", details.cwd), styles.dim)]);
        if details.output.is_empty() {
            lines.push(vec![("(no output)".to_owned(), styles.dim)]);
        }
        lines.extend(
            details
                .output
                .lines()
                .map(|line| vec![(line.to_owned(), styles.text)]),
        );
        let note = details
            .cut
            .then(|| "only the last 1 MiB of the output is kept".to_owned());
        let mut view = Details::new(title, lines, note);
        // The next layout brings it to the last row. Not the largest number:
        // a click before that adds to it.
        view.top = usize::MAX / 2;
        view
    }

    /// A key while the box is open.
    pub(super) fn background_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        let mut effects = vec![Effect::Redraw];
        let Some(open) = &mut self.background_box else {
            return effects;
        };
        open.notice = None;
        // Stopping a command waits for a yes.
        if let Some((id, _)) = open.confirm.take() {
            if matches!(key.code, KeyCode::Char('y' | 'Y')) {
                open.stale = true;
                effects.push(Effect::Request(Request::StopCommand {
                    session: self.session.name.clone(),
                    id,
                }));
            }
            return effects;
        }
        let moved = match key.code {
            KeyCode::Enter => {
                if let Some(job) = open.selected() {
                    effects.push(Effect::Request(Request::Background {
                        session: self.session.name.clone(),
                        id: Some(job.id.clone()),
                        full: true,
                    }));
                }
                false
            }
            KeyCode::Char('s') => {
                open.confirm = open
                    .selected()
                    .filter(|job| job.end.is_none())
                    .map(|job| (job.id.clone(), job.command.clone()));
                false
            }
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
