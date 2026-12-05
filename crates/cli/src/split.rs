use std::iter;

use clap::{Arg, Command};
use raddle_model::{OptionError, is_option};

const END: &str = "--";
const LONG: &str = "--";
const SHORT: char = '-';
const VALUE: char = '=';

pub type Split = (Vec<String>, Vec<String>);

pub fn split(command: &Command, arguments: impl IntoIterator<Item = String>) -> Result<Split, OptionError> {
    let mut arguments = arguments.into_iter();
    let mut globals = arguments.next().into_iter().collect::<Vec<_>>();
    let mut tasks = Vec::new();
    while let Some(argument) = arguments.next() {
        if argument == END {
            tasks.extend(arguments);
            break;
        }
        if !is_option(&argument) {
            tasks.push(argument);
            continue;
        }
        match takes_value(command, &argument) {
            Some(false) => globals.push(argument),
            Some(true) => globals.extend(iter::once(argument).chain(arguments.next())),
            None if tasks.is_empty() => return Err(OptionError::unknown(&argument)),
            None => tasks.push(argument),
        }
    }
    Ok((globals, tasks))
}

fn takes_value(command: &Command, argument: &str) -> Option<bool> {
    let option = |known: &dyn Fn(&Arg) -> bool| {
        command
            .get_arguments()
            .find(|candidate| known(candidate))
            .map(|found| found.get_action().takes_values())
    };
    if let Some(long) = argument.strip_prefix(LONG) {
        let (name, inline) = long.split_once(VALUE).map_or((long, false), |(name, _)| (name, true));
        return option(&|candidate| candidate.get_long() == Some(name)).map(|takes| takes && !inline);
    }
    let mut short = argument.strip_prefix(SHORT)?.chars();
    let flag = short.next()?;
    let attached = short.next().is_some();
    option(&|candidate| candidate.get_short() == Some(flag)).map(|takes| takes && !attached)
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
