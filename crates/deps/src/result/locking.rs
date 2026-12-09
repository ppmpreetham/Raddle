mod file;

use bumpalo::Bump;
use raddle_model::{Build, ConfigurationId, FailOn, LockMode};

use super::{
    builder::{Resolution, Visit},
    config::{self, LOCK_ID_SEPARATOR, LOCK_TASK, MODULE_SEPARATOR, WILDCARD},
    descriptor::{Coordinates, Dependency, Options, Pin, Target},
    error::{self, Failure, Reason},
    version::{Requested, Rich},
};

pub struct Lock<'a> {
    validate: bool,
    locked: Vec<(Coordinates<'a>, &'a str)>,
    ignored: Filter<'a>,
    constraints: &'a [Dependency<'a>],
}

impl<'a> Lock<'a> {
    pub const fn constraints(&self) -> &'a [Dependency<'a>] {
        self.constraints
    }
}

#[derive(Default)]
struct Filter<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Filter<'a> {
    fn parse(notations: &'a [String], context: &str, full_wildcard: bool) -> Result<Self, Failure> {
        let invalid = |notation: &str| {
            Failure::Local(format!(
                "{context} format must be <group>:<artifact> but '{notation}' is invalid."
            ))
        };
        let mut filters = Vec::new();
        for notations in notations {
            for notation in notations.split(LOCK_ID_SEPARATOR) {
                let mut parts = notation.trim_end_matches(MODULE_SEPARATOR).split(MODULE_SEPARATOR);
                let (Some(group), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
                    return Err(invalid(notation));
                };
                let misplaced = |part: &str| part.contains(WILDCARD) && !part.ends_with(WILDCARD);
                let everything = group == WILDCARD && name == WILDCARD;
                if misplaced(group) || misplaced(name) || (everything && !full_wildcard) {
                    return Err(invalid(notation));
                }
                filters.push((group, name));
            }
        }
        Ok(Self(filters))
    }

    fn matches(&self, module: Coordinates<'_>) -> bool {
        let matches = |test: &str, candidate: &str| match test.strip_suffix(WILDCARD) {
            Some(prefix) => candidate.starts_with(prefix),
            None => candidate == test,
        };
        self.0
            .iter()
            .any(|&(group, name)| matches(group, module.group) && matches(name, module.name))
    }
}

fn regenerate(build: &Build, configuration: ConfigurationId) -> String {
    let projects = build.projects();
    let path = projects
        .path(build.configurations().get(configuration).project())
        .to_string();
    let separator = if path.ends_with(MODULE_SEPARATOR) { "" } else { ":" };
    format!("# To regenerate this file, run: ./gradlew {path}{separator}{LOCK_TASK} --write-locks")
}

pub fn load<'a>(
    build: &'a Build,
    arena: &'a Bump,
    configuration: ConfigurationId,
) -> Result<Option<Lock<'a>>, Failure> {
    let configurations = build.configurations();
    let declared = configurations.get(configuration);
    let (project, name) = (declared.project(), declared.name());
    let strategies = build.strategies();
    let locking = strategies.locking(project);
    let properties = build.properties();
    let write = properties.writes().locks;
    if !strategies.is_locked(project, configuration) {
        if write {
            file::update(locking.file(), name, None, &regenerate(build, configuration))?;
        }
        return Ok(None);
    }
    let strategy = strategies.strategy(configuration);
    if strategy.fails_on(FailOn::DynamicVersions) {
        return Err(Failure::Local(
            "Both dependency locking and fail on dynamic versions are enabled. You must choose between the two modes."
                .to_owned(),
        ));
    }
    if strategy.fails_on(FailOn::ChangingVersions) {
        return Err(Failure::Local(
            "Both dependency locking and fail on changing versions are enabled. You must choose between the two modes."
                .to_owned(),
        ));
    }
    let update = Filter::parse(properties.writes().updates, "Update lock", true)?;
    let ignored = Filter::parse(locking.ignored(), "Ignored dependencies", false)?;
    let partial = !update.0.is_empty();
    let mut lock = Lock {
        validate: false,
        locked: Vec::new(),
        ignored,
        constraints: &[],
    };
    if write && !partial {
        return Ok(Some(lock));
    }
    let state = file::read(locking.file())?;
    let owner = declared.display(build.projects()).to_string();
    let Some(entries) = state.get(name) else {
        if locking.mode() == LockMode::Strict {
            let mut owner = owner;
            owner[..1].make_ascii_uppercase();
            return Err(Failure::Local(format!(
                "Locking strict mode: {owner} is locked but does not have lock state."
            )));
        }
        return Ok(Some(lock));
    };
    for entry in entries {
        let mut parts = entry.trim_end_matches(MODULE_SEPARATOR).split(MODULE_SEPARATOR);
        let (Some(group), Some(module), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(Failure::LockState {
                owner,
                reason: Reason(format!(
                    "The module notation does not respect the lock file format of 'group:name:version' - received '{entry}'"
                )),
            });
        };
        let module = Coordinates {
            group: arena.alloc_str(group),
            name: arena.alloc_str(module),
        };
        if !lock.ignored.matches(module) && !update.matches(module) {
            lock.locked.push((module, arena.alloc_str(version)));
        }
    }
    lock.validate = !partial && locking.mode() != LockMode::Lenient;
    let validate = lock.validate;
    lock.constraints = arena.alloc_slice_fill_iter(lock.locked.iter().map(|&(module, version)| Dependency {
        target: Target::Module {
            module,
            version: if validate {
                Requested::Rich(arena.alloc(Rich {
                    required: version,
                    preferred: "",
                    strict: version,
                    rejected: &[],
                }))
            } else {
                Requested::Required(version)
            },
        },
        configuration: None,
        artifact: None,
        transitive: false,
        constraint: true,
        options: Options {
            pin: Pin::Locked,
            ..Options::default()
        },
        excludes: &[],
        attributes: &[],
        capabilities: &[],
    }));
    Ok(Some(lock))
}

pub fn check(build: &Build, configuration: ConfigurationId, resolution: &mut Resolution<'_>, lock: &Lock<'_>) {
    let mut resolved: Vec<(Coordinates<'_>, &str)> = Vec::new();
    let mut remaining = Vec::new();
    lock.locked.iter().rev().for_each(|&(module, version)| {
        if !remaining.iter().any(|&(known, _)| known == module) {
            remaining.push((module, version));
        }
    });
    remaining.reverse();
    let mut extra = Vec::new();
    let mut forced = Vec::new();
    for (node, visit) in resolution.nodes() {
        let (Visit::Module { module, version, .. } | Visit::Variant { module, version, .. }) = visit else {
            continue;
        };
        if version.is_empty() || resolved.contains(&(module, version)) {
            continue;
        }
        resolved.push((module, version));
        if !lock.validate {
            continue;
        }
        match remaining.iter().position(|&(locked, _)| locked == module) {
            None if !lock.ignored.matches(module) => extra.push((module, version)),
            None => {}
            Some(index) => {
                let (_, locked) = remaining.swap_remove(index);
                if locked != version && !resolution.is_rejected(node) {
                    forced.push((module, locked, version));
                }
            }
        }
    }
    let failure = remaining.first().filter(|_| lock.validate)
        .map(|(module, version)| {
            format!("Did not resolve '{module}{MODULE_SEPARATOR}{version}' which is part of the dependency lock state")
        })
        .or_else(|| {
            extra.first().map(|(module, version)| {
                format!("Resolved '{module}{MODULE_SEPARATOR}{version}' which is not part of the dependency lock state")
            })
        })
        .or_else(|| {
            forced.first().map(|(module, locked, version)| {
                format!(
                    "Did not resolve '{module}{MODULE_SEPARATOR}{locked}' which has been forced / substituted to a different version: '{version}'"
                )
            })
        });
    if let Some(failure) = failure {
        resolution.abort(Failure::Local(failure));
        return;
    }
    if !build.properties().writes().locks || resolution.has_failures() {
        return;
    }
    let mut entries = resolved
        .iter()
        .filter(|&&(module, _)| !lock.ignored.matches(module))
        .map(|(module, version)| format!("{module}{MODULE_SEPARATOR}{version}"))
        .collect::<Vec<_>>();
    entries.sort_unstable();
    let declared = build.configurations().get(configuration);
    let locking = build.strategies().locking(declared.project());
    if let Err(failure) = file::update(
        locking.file(),
        declared.name(),
        Some(entries),
        &regenerate(build, configuration),
    ) {
        resolution.abort(failure);
    }
}
