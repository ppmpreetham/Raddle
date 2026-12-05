use clap::{Arg, Command};

const LONG: &str = "--";
const SHORT: char = '-';
const VALUE: char = '=';

pub fn split(command: &Command, arguments: impl IntoIterator<Item = String>) -> (Vec<String>, Vec<String>) {
    let mut arguments = arguments.into_iter();
    let mut globals = arguments.next().into_iter().collect::<Vec<_>>();
    let mut tasks = Vec::new();
    while let Some(argument) = arguments.next() {
        match takes_value(command, &argument) {
            None => tasks.push(argument),
            Some(false) => globals.push(argument),
            Some(true) => globals.extend([argument].into_iter().chain(arguments.next())),
        }
    }
    (globals, tasks)
}

fn takes_value(command: &Command, argument: &str) -> Option<bool> {
    let option = |known: &dyn Fn(&Arg) -> bool| {
        command
            .get_arguments()
            .find(|candidate| known(candidate))
            .map(|found| found.get_action().takes_values())
    };
    if let Some(long) = argument.strip_prefix(LONG).filter(|long| !long.is_empty()) {
        let (name, inline) = long.split_once(VALUE).map_or((long, false), |(name, _)| (name, true));
        return option(&|candidate| candidate.get_long() == Some(name)).map(|takes| takes && !inline);
    }
    let mut short = argument.strip_prefix(SHORT)?.chars();
    let flag = short.next()?;
    let attached = short.next().is_some();
    option(&|candidate| candidate.get_short() == Some(flag)).map(|takes| takes && !attached)
}
