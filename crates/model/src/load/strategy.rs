use super::{
    ModuleDependency, NotationError, Path, ProjectId, Projects, ReferenceError,
    config::MODULE_SEPARATOR,
    dependencies::{FailOn, SelectorFile, StrategyFile, SubstitutionFile},
    dependency::{ComponentSelector, ConflictResolution, Module, ResolutionStrategy, Substitute, Substitution},
    file::{Reference, Unresolved},
};

pub fn resolve(file: StrategyFile, projects: &Projects, owner: ProjectId) -> Result<ResolutionStrategy, Unresolved> {
    let StrategyFile {
        force,
        fail_on,
        prefer_project_modules,
        substitute,
    } = file;
    let fails = |failure| fail_on.contains(&failure) || fail_on.contains(&FailOn::NonReproducibleResolution);
    let conflict = match (fail_on.contains(&FailOn::VersionConflict), prefer_project_modules) {
        (true, _) => ConflictResolution::Strict,
        (false, true) => ConflictResolution::PreferProjectModules,
        (false, false) => ConflictResolution::Latest,
    };
    Ok(ResolutionStrategy {
        forced: force.iter().map(versioned).collect::<Result<_, _>>()?,
        conflict,
        fail_on_dynamic: fails(FailOn::DynamicVersions),
        fail_on_changing: fails(FailOn::ChangingVersions),
        substitutions: substitute
            .into_iter()
            .map(|file| substitution(file, projects, owner))
            .collect::<Result<_, _>>()?,
    })
}

fn substitution(file: SubstitutionFile, projects: &Projects, owner: ProjectId) -> Result<Substitution, Unresolved> {
    let span = match &file.target {
        SelectorFile::Module(reference) | SelectorFile::Project(reference) => reference.span(),
    };
    let target = match selector(projects, owner, file.target)? {
        ComponentSelector::Version(dependency) => {
            let (module, version) = dependency.into_target();
            Substitute::Module { module, version }
        }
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
                _ => versioned(&module).map(ComponentSelector::Version),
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

fn versioned(reference: &Reference) -> Result<ModuleDependency, Unresolved> {
    reference.get_ref().parse().map_err(|error: NotationError| Unresolved {
        reason: error.into(),
        span: reference.span().into(),
    })
}
