use clap::{ArgAction, ArgMatches, Args, Command, FromArgMatches, arg};
use miette::{Result, miette};
use raddle_exec::Verbosity;
use raddle_model::Properties;

use super::config::{LEVEL_FLAGS, LOG_LEVEL_HINT, LOG_LEVEL_NAMES, LOG_LEVEL_PROPERTY};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug,
    Info,
    Lifecycle,
    Warn,
    Quiet,
}

impl LogLevel {
    const ALL: [Self; 5] = [Self::Debug, Self::Info, Self::Lifecycle, Self::Warn, Self::Quiet];

    pub fn shows_lifecycle(self) -> bool {
        self <= Self::Lifecycle
    }

    pub fn shows_warnings(self) -> bool {
        self <= Self::Warn
    }

    pub const fn verbosity(self) -> Verbosity {
        match self {
            Self::Debug | Self::Info => Verbosity::Info,
            Self::Lifecycle => Verbosity::Lifecycle,
            Self::Warn | Self::Quiet => Verbosity::Quiet,
        }
    }
}

#[derive(Debug, Default)]
pub struct Logging {
    command_line: Option<LogLevel>,
}

impl Logging {
    pub const fn command_line(&self) -> Option<LogLevel> {
        self.command_line
    }

    pub fn level(&self, properties: &Properties) -> Result<LogLevel> {
        let configured = properties.build_option(LOG_LEVEL_PROPERTY).map(|value| {
            LOG_LEVEL_NAMES
                .iter()
                .position(|name| value.eq_ignore_ascii_case(name))
                .map(|index| LogLevel::ALL[index])
                .ok_or_else(|| {
                    miette!(
                        "Value '{value}' given for {LOG_LEVEL_PROPERTY} Gradle property is invalid ({LOG_LEVEL_HINT})"
                    )
                })
        });
        self.command_line
            .map(Ok)
            .or(configured)
            .unwrap_or(Ok(LogLevel::Lifecycle))
    }
}

impl FromArgMatches for Logging {
    fn from_arg_matches(matches: &ArgMatches) -> Result<Self, clap::Error> {
        let mut logging = Self::default();
        logging.update_from_arg_matches(matches)?;
        Ok(logging)
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> Result<(), clap::Error> {
        self.command_line = LEVEL_FLAGS
            .into_iter()
            .zip([LogLevel::Quiet, LogLevel::Warn, LogLevel::Info, LogLevel::Debug])
            .find(|(id, _)| matches.get_flag(id))
            .map(|(_, level)| level);
        Ok(())
    }
}

impl Args for Logging {
    fn augment_args(command: Command) -> Command {
        let exclusive = |id: &'static str| LEVEL_FLAGS.into_iter().filter(move |other| *other != id);
        command.args([
            arg!(-q --quiet "Logs errors only.")
                .action(ArgAction::SetTrue)
                .overrides_with_all(exclusive("quiet")),
            arg!(-w --warn "Sets the log level to warn.")
                .action(ArgAction::SetTrue)
                .overrides_with_all(exclusive("warn")),
            arg!(-i --info "Sets the log level to info.")
                .action(ArgAction::SetTrue)
                .overrides_with_all(exclusive("info")),
            arg!(-d --debug "Sets log level to debug. Includes the normal stacktrace.")
                .action(ArgAction::SetTrue)
                .overrides_with_all(exclusive("debug")),
        ])
    }

    fn augment_args_for_update(command: Command) -> Command {
        Self::augment_args(command)
    }
}

#[cfg(test)]
mod tests {
    use std::iter;

    use clap::Parser;

    use super::{LogLevel, Logging};

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        logging: Logging,
    }

    #[test]
    fn the_last_log_level_option_wins_like_gradle() {
        let level = |arguments: &[&str]| {
            Probe::parse_from(iter::once("raddle").chain(arguments.iter().copied()))
                .logging
                .command_line()
        };
        assert_eq!(level(&[]), None);
        assert_eq!(level(&["-q", "-i"]), Some(LogLevel::Info));
        assert_eq!(level(&["--debug", "-w"]), Some(LogLevel::Warn));
        assert_eq!(level(&["-i", "--quiet"]), Some(LogLevel::Quiet));
    }
}
