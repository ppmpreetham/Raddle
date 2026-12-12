use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command as Process,
};

use raddle_deps::Session;
use raddle_model::{Build, Launch};

use super::{
    ActionError,
    config::{CLASSPATH_FLAG, CLASSPATH_SEPARATOR, JAR_FLAG, JAVA},
    entries,
    fingerprint,
    home,
    tool,
};

pub fn command(
    context: (&Build, &Session),
    dir: &Path,
    launch: &Launch,
    args: &[String],
) -> Result<(Process, PathBuf), ActionError> {
    let java = tool(&home()?, JAVA);
    let classpath = entries(fingerprint::roots(context, dir, &launch.classpath)?)?;
    let mut process = Process::new(&java);
    process.args(&launch.jvm_args);
    match (&launch.main_class, classpath.as_slice()) {
        (None, [jar]) => process.arg(JAR_FLAG).arg(jar),
        (None, _) => return Err(ActionError::NoMainClass),
        (Some(main_class), []) => process.arg(main_class),
        (Some(main_class), paths) => process.arg(CLASSPATH_FLAG).arg(joined(paths)).arg(main_class),
    };
    process.args(args);
    Ok((process, java))
}

fn joined(paths: &[PathBuf]) -> OsString {
    paths.iter().fold(OsString::new(), |mut joined, path| {
        if !joined.is_empty() {
            joined.push(CLASSPATH_SEPARATOR);
        }
        joined.push(path);
        joined
    })
}
