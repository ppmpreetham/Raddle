mod component;

pub use component::components;

use std::path::Path as FsPath;

use indexmap::IndexMap;

use super::{
    AttributeValue, ModuleDependency, NotationError, Path, ProjectId, Projects, ReferenceError,
    config::{LOCK_FILE, MODULE_SEPARATOR, WILDCARD},
    dependencies::{
        CapabilityChoice, CapabilityRuleFile, CapabilityRulesFile, ComponentFile, DependencyRulesFile,
        EachDependencyFile, FileRuleFile, FilesRulesFile, LockingFile, ModificationFile, ModuleFile,
        RuleDependencyFile, RuleDependencyTable, SelectorFile, StrategyFile, SubstitutionFile, VariantRuleFile,
    },
    dependency::{
        Addition, CapabilityRules, ComponentDetails, ComponentRule, DependencyRule, DependencyRules, FileRules,
        Modification, Module, ModulePattern, PlatformOwner, RuleDependency, RuleTarget, Substitute, VariantRule,
        VersionConstraint,
    },
    file::{Reference, Unresolved},
    resolution::{
        CapabilityRule, CapabilitySelect, ComponentSelector, Locking, Replacement, ResolutionStrategy, SelectionRule,
        Substitution,
    },
};

pub fn resolve(file: StrategyFile, projects: &Projects, owner: ProjectId) -> Result<ResolutionStrategy, Unresolved> {
    let StrategyFile {
        force,
        fail_on,
        substitute,
        each_dependency,
        component_selection,
        cache_dynamic_versions_for,
        cache_changing_modules_for,
        prefer_project_modules,
        capabilities,
        dependency_locking,
    } = file;
    Ok(ResolutionStrategy {
        forced: force.iter().map(versioned).collect::<Result<_, _>>()?,
        fail_on,
        substitutions: substitute
            .into_iter()
            .map(|file| substitution(file, projects, owner))
            .collect::<Result<_, _>>()?,
        rules: each_dependency.into_iter().map(rule).collect::<Result<_, _>>()?,
        selection: component_selection
            .into_iter()
            .map(|file| {
                Ok(SelectionRule {
                    pattern: component::pattern(&file.module, file.module.get_ref())?,
                    reject: file.reject,
                    because: file.because,
                })
            })
            .collect::<Result<_, _>>()?,
        capabilities: capabilities
            .into_iter()
            .map(capability_rule)
            .collect::<Result<_, _>>()?,
        locking: dependency_locking,
        cache_dynamic_versions_for,
        cache_changing_modules_for,
        prefer_project_modules,
    })
}

fn rule(file: EachDependencyFile) -> Result<DependencyRule, Unresolved> {
    let invalid = |reference: &Reference| Unresolved {
        reason: NotationError(reference.get_ref().to_owned()).into(),
        span: reference.span().into(),
    };
    let target = match (file.use_version, file.use_target) {
        (Some(_), Some(target)) => return Err(invalid(&target)),
        (Some(version), None) => Some(RuleTarget::Version(
            VersionConstraint::parse(&version).ok_or_else(|| invalid(&file.module))?,
        )),
        (None, Some(target)) => Some(versioned(&target).map(|(module, version)| RuleTarget::Module(module, version))?),
        (None, None) => None,
    };
    Ok(DependencyRule {
        pattern: component::pattern(&file.module, file.module.get_ref())?,
        target,
        because: file.because,
    })
}

fn capability_rule(file: CapabilityRuleFile) -> Result<CapabilityRule, Unresolved> {
    let (highest, selected) = match file.choice {
        CapabilityChoice::Highest => (true, None),
        CapabilityChoice::Select { select, variant } => {
            let notation = || Unresolved {
                reason: ReferenceError::ComponentNotation(select.get_ref().to_owned()),
                span: select.span().into(),
            };
            if select.get_ref().split(MODULE_SEPARATOR).count() != 3 {
                return Err(notation());
            }
            let (module, version) = coordinates(&select)?;
            let version = version.ok_or_else(notation)?;
            (
                false,
                Some(CapabilitySelect {
                    module,
                    version,
                    variant,
                }),
            )
        }
    };
    Ok(CapabilityRule {
        capability: file
            .capability
            .as_ref()
            .map(|capability| coordinates(capability).map(|(module, _)| module))
            .transpose()?,
        highest,
        selected,
        because: file.because,
    })
}

fn coordinates(reference: &Reference) -> Result<(Module, Option<String>), Unresolved> {
    let mut parts = reference.get_ref().split(MODULE_SEPARATOR).map(str::trim);
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(group), Some(name), version, None)
            if !group.is_empty() && !name.is_empty() && version.is_none_or(|version| !version.is_empty()) =>
        {
            Ok((
                Module::new(group.to_owned(), name.to_owned()),
                version.map(str::to_owned),
            ))
        }
        _ => Err(Unresolved {
            reason: NotationError(reference.get_ref().to_owned()).into(),
            span: reference.span().into(),
        }),
    }
}

fn substitution(file: SubstitutionFile, projects: &Projects, owner: ProjectId) -> Result<Substitution, Unresolved> {
    let span = match &file.target {
        SelectorFile::Module(reference) | SelectorFile::Project(reference) => reference.span(),
    };
    let target = match selector(projects, owner, file.target)? {
        ComponentSelector::Version { module, version } => Substitute::Module {
            module,
            version,
            attributes: file.attributes,
            category: file.category,
            capabilities: file.capabilities,
        },
        ComponentSelector::Project(project) => Substitute::Project(project),
        ComponentSelector::Module(_) => {
            return Err(Unresolved {
                reason: ReferenceError::Unversioned,
                span: span.into(),
            });
        }
    };
    Ok(Substitution {
        substituted: selector(projects, owner, file.substituted)?,
        target,
        artifacts: file.artifacts,
        because: file.because,
    })
}

fn selector(projects: &Projects, owner: ProjectId, file: SelectorFile) -> Result<ComponentSelector, Unresolved> {
    match file {
        SelectorFile::Module(module) => {
            let mut parts = module.get_ref().split(MODULE_SEPARATOR);
            match (parts.next(), parts.next(), parts.next()) {
                (Some(group), Some(name), None) if !group.is_empty() && !name.is_empty() => Ok(
                    ComponentSelector::Module(Module::new(group.to_owned(), name.to_owned())),
                ),
                _ => versioned(&module).map(|(module, version)| ComponentSelector::Version { module, version }),
            }
        }
        SelectorFile::Project(project) => {
            let unresolved = |reason| Unresolved {
                reason,
                span: project.span().into(),
            };
            let path = Path::parse(project.get_ref()).ok_or_else(|| unresolved(ReferenceError::Empty))?;
            let path = projects.path(owner).absolute(path);
            projects
                .find(&path)
                .map(ComponentSelector::Project)
                .ok_or_else(|| unresolved(ReferenceError::Project(path)))
        }
    }
}

fn versioned(reference: &Reference) -> Result<(Module, VersionConstraint), Unresolved> {
    reference
        .get_ref()
        .parse()
        .map(ModuleDependency::into_target)
        .map_err(|error: NotationError| Unresolved {
            reason: error.into(),
            span: reference.span().into(),
        })
}

fn module(reference: &Reference) -> Result<Module, Unresolved> {
    let mut parts = reference.get_ref().split(MODULE_SEPARATOR);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(group), Some(name), None) if !group.is_empty() && !name.is_empty() => {
            Ok(Module::new(group.to_owned(), name.to_owned()))
        }
        _ => Err(Unresolved {
            reason: NotationError(reference.get_ref().to_owned()).into(),
            span: reference.span().into(),
        }),
    }
}

pub fn replacements(modules: IndexMap<Reference, ModuleFile>) -> Result<Vec<Replacement>, Unresolved> {
    modules
        .into_iter()
        .try_fold(Vec::new(), |mut replacements, (source, file)| {
            let (target, span) = (module(&file.replaced_by)?, file.replaced_by.span());
            let source = module(&source)?;
            let failed = |reason| Unresolved {
                reason,
                span: span.into(),
            };
            if source == target {
                return Err(failed(ReferenceError::SelfReplacement(format!("{source}->{target}"))));
            }
            let mut visited = vec![&source, &target];
            let mut next = replacements.iter().find(|known: &&Replacement| known.source == target);
            while let Some(known) = next {
                if visited.contains(&&known.target) {
                    let path = visited.iter().map(ToString::to_string).collect::<Vec<_>>().join("->");
                    return Err(failed(ReferenceError::ReplacementCycle(format!(
                        "{source}->{target} because it introduces a cycle: {path}->{source}"
                    ))));
                }
                visited.push(&known.target);
                next = replacements.iter().find(|candidate| candidate.source == known.target);
            }
            replacements.push(Replacement { source, target });
            Ok(replacements)
        })
}

pub fn locking(dir: &FsPath, file: LockingFile) -> Locking {
    Locking {
        all: file.lock_all_configurations,
        mode: file.lock_mode,
        file: dir.join(file.lock_file.as_deref().unwrap_or(LOCK_FILE)),
        ignored: file.ignored_dependencies,
    }
}
