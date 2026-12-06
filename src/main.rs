//! `sprcode`: AI coding agent for the terminal. Behaviour: `spec/`.

use std::process::ExitCode;

use clap::CommandFactory;
use clap_complete::CompleteEnv;

use sprcode::cli::Cli;
use sprcode::command::Context;
use sprcode::command::completion::COMPLETE_ENV;
use sprcode::error::Error;
use sprcode::log;
use sprcode::output::note;
use sprcode::paths::{self, Moved};
use sprcode::startup::Startup;

fn main() -> ExitCode {
    // Answers `COMPLETE=<shell> sprcode -- <words>` and exits; must run before
    // anything is written to standard output.
    CompleteEnv::with_factory(Cli::command)
        .var(COMPLETE_ENV)
        .complete();

    let cli = match Cli::parse_args(std::env::args_os()) {
        Ok(cli) => cli,
        Err(err) => {
            // Help and version exit 0, usage errors exit 2.
            let _ = err.print();
            return ExitCode::from(u8::try_from(err.exit_code()).unwrap_or(2));
        }
    };

    // The order of RFC 0026: the environment once, the paths from it, the
    // log, then the command.
    let startup = Startup::from_process();
    // `sprcode` was `codeagent` before 1.2.0: its directories move once.
    for moved in paths::move_old_dirs(&startup) {
        match moved {
            Moved::Done(old, new) => note(&format!(
                "moved {} to {}",
                startup.tilde(&old),
                startup.tilde(&new)
            )),
            Moved::Kept(old, why) => warn(&format!("{} not moved: {why}", startup.tilde(&old))),
        }
    }
    let role = cli.role();
    // A server started by a client would only repeat the client's warning.
    if role != log::Role::Server {
        for warning in startup.old_var_warnings() {
            warn(&warning);
        }
    }
    let ctx = Context::new(startup, cli.config.clone());
    if let Err(err) = log::init(&ctx.paths, &ctx.startup, role)
        && role.warns()
    {
        warn(&format!("{err}; logging is off"));
    }
    let command = cli.into_command();
    let command = command.execute();
    tracing::info!(command = command.name(), "start");

    match command.run(&ctx) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!(command = command.name(), error = %err);
            report(&err);
            ExitCode::from(err.exit_code())
        }
    }
}

/// Prints an error on standard error; configuration errors one per line.
fn report(err: &Error) {
    match err {
        Error::Exit(_) => {}
        Error::Config(errors) => {
            for error in &errors.0 {
                note(&error.to_string());
            }
        }
        _ => note(&err.to_string()),
    }
}

fn warn(message: &str) {
    note(&format!("warning: {message}"));
}
