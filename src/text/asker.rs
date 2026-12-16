//! Answering questions with lines of text (see `spec/command.md`,
//! "sprcode chat").

use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;

use crate::events::{Question, Reply};
use crate::turn::Asker;

use super::dialog::{Dialog, Step};
use super::question::{Style, render_question_styled};
use crate::sync::lock;

type Input = Arc<Mutex<Box<dyn BufRead + Send>>>;
type Output = Arc<Mutex<Box<dyn Write + Send>>>;

/// Shows each question on `output` and reads the answer from `input`.
/// Reading blocks, so it runs on a blocking thread.
#[derive(Clone)]
pub struct LineAsker {
    input: Input,
    output: Output,
    style: Style,
}

/// Who answered, in `question_closed`.
const BY: &str = "terminal";

impl LineAsker {
    pub fn new(
        input: Box<dyn BufRead + Send>,
        output: Box<dyn Write + Send>,
        style: Style,
    ) -> LineAsker {
        LineAsker {
            input: Arc::new(Mutex::new(input)),
            output: Arc::new(Mutex::new(output)),
            style,
        }
    }
}

impl Asker for LineAsker {
    fn ask<'a>(&'a self, question: &'a Question) -> BoxFuture<'a, Reply> {
        let this = self.clone();
        let question = question.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || this.dialog(&question))
                .await
                .unwrap_or(Reply::NoOne)
        })
    }

    fn reject(&self, _question: &Question, _by: &str, message: &str) {
        self.write(&format!("  not accepted: {message}\n"));
    }
}

impl LineAsker {
    fn write(&self, text: &str) {
        let mut out = lock(&self.output);
        let _ = out.write_all(text.as_bytes());
        let _ = out.flush();
    }

    /// A line without its newline; `None` at the end of input.
    fn read(&self, prompt: &str) -> Option<String> {
        self.write(prompt);
        let mut line = String::new();
        let mut input = lock(&self.input);
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim().to_owned()),
        }
    }

    /// Shows the question and reads until there is an answer.
    fn dialog(&self, question: &Question) -> Reply {
        self.write(&render_question_styled(question, &self.style));
        let mut dialog = Dialog::new(question.clone(), false);
        loop {
            let Some(line) = self.read(dialog.prompt()) else {
                return Reply::NoOne;
            };
            match dialog.line(&line) {
                Step::Again(text) => self.write(&text),
                Step::Answer(answer) => {
                    return Reply::Answer {
                        answer,
                        by: BY.to_owned(),
                    };
                }
                // Not offered without a pager.
                Step::View => {}
            }
        }
    }
}
