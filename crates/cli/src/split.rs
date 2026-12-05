use std::iter;

use clap::{Arg, Command};
use raddle_model::{OptionError, Token};

use super::config::END_OF_OPTIONS;

pub type Split = (Vec<String>, Vec<String>);

pub fn split(command: &Command, arguments: impl IntoIterator<Item = String>) -> Result<Split, OptionError> {
    let mut arguments = arguments.into_iter();
    let mut globals = arguments.next().into_iter().collect::<Vec<_>>();
    let mut tasks = Vec::new();
    while let Some(argument) = arguments.next() {
        if argument == END_OF_OPTIONS {
            tasks.extend(arguments);
            break;
        }
        let Some(token) = Token::parse(&argument) else {
            tasks.push(argument);
            continue;
        };
        match takes_value(command, token) {
            Some(false) => globals.push(argument),
            Some(true) => globals.extend(iter::once(argument).chain(arguments.next())),
            None if tasks.is_empty() => return Err(OptionError::unknown(token)),
            None => tasks.push(argument),
        }
    }
    Ok((globals, tasks))
}

fn takes_value(command: &Command, token: Token) -> Option<bool> {
    let option = |known: &dyn Fn(&Arg) -> bool| {
        command
            .get_arguments()
            .find(|candidate| known(candidate))
            .map(|found| found.get_action().takes_values())
    };
    match token {
        Token::Long { name, value } => {
            option(&|candidate| candidate.get_long() == Some(name)).map(|takes| takes && value.is_none())
        }
        Token::Short(text) => {
            let flag = text.chars().next()?;
            option(&|candidate| candidate.get_short() == Some(flag)).map(|takes| takes && text.len() == flag.len_utf8())
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;
    use crate::args::Args;

    fn run(arguments: &[&str]) -> Result<Split, String> {
        let mut command = Args::command();
        command.build();
        let arguments = iter::once("raddle").chain(arguments.iter().copied()).map(str::to_owned);
        split(&command, arguments)
            .map(|(globals, tasks)| (globals.into_iter().skip(1).collect(), tasks))
            .map_err(|error| error.to_string())
    }

    fn owned(arguments: &[&str]) -> Vec<String> {
        arguments.iter().copied().map(str::to_owned).collect()
    }

    #[test]
    fn known_options_are_global_anywhere() {
        assert_eq!(
            run(&["-x", "test", "build", "--continue", "-xcheck", "-p=dir"]),
            Ok((
                owned(&["-x", "test", "--continue", "-xcheck", "-p=dir"]),
                owned(&["build"])
            ))
        );
    }

    #[test]
    fn unknown_options_before_the_first_task_fail_like_gradle() {
        let cases = [
            ("-z", "-z"),
            ("-zq", "-z"),
            ("-z=1", "-z"),
            ("--bogus", "--bogus"),
            ("--bogus=1", "--bogus"),
        ];
        cases.into_iter().for_each(|(argument, shown)| {
            assert_eq!(
                run(&[argument, "build"]),
                Err(format!("Unknown command-line option '{shown}'."))
            );
        });
    }

    #[test]
    fn unknown_options_after_a_task_belong_to_it() {
        assert_eq!(
            run(&["tasks", "--all", "-z"]),
            Ok((Vec::new(), owned(&["tasks", "--all", "-z"])))
        );
    }

    #[test]
    fn double_dash_ends_options() {
        assert_eq!(
            run(&["-q", "--", "-x", "--weird"]),
            Ok((owned(&["-q"]), owned(&["-x", "--weird"])))
        );
    }

    #[test]
    fn a_lone_dash_is_a_task() {
        assert_eq!(run(&["-"]), Ok((Vec::new(), owned(&["-"]))));
    }
}
