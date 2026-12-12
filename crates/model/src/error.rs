use std::{
    borrow::Cow,
    fmt::{self, Display},
    io,
    path::PathBuf,
};

use miette::{Diagnostic, NamedSource, SourceSpan};
use thiserror::Error;

use super::{
    Path,
    config::IDENTIFIER_PATTERN,
    name::{NameError, TaskProperty, TaskType},
};

pub type Source = NamedSource<String>;

#[derive(Debug, Error, Diagnostic)]
#[error(transparent)]
#[diagnostic(transparent)]
pub struct LoadError(Box<LoadErrorKind>);

impl<E: Into<LoadErrorKind>> From<E> for LoadError {
    fn from(kind: E) -> Self {
        Self(Box::new(kind.into()))
    }
}

impl LoadError {
    #[must_use]
    pub fn kind(&self) -> &LoadErrorKind {
        &self.0
    }
}

#[derive(Debug, Error, Diagnostic)]
pub enum LoadErrorKind {
    #[error("could not read {}", .path.display())]
    #[diagnostic(code(raddle::read))]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not load properties from '{}'.", .path.display())]
    #[diagnostic(code(raddle::properties))]
    Properties {
        path: PathBuf,
        #[source]
        source: java_properties::PropertiesError,
    },
    #[error("The specified initialization script '{}' does not exist.", .0.display())]
    #[diagnostic(code(raddle::missing_init_script))]
    MissingInitScript(PathBuf),
    #[error("The specified initialization script '{}' is not a file.", .0.display())]
    #[diagnostic(code(raddle::init_script_not_file))]
    InitScriptNotFile(PathBuf),
    #[error("Directory '{}' does not contain a Raddle build.", .dir.display())]
    #[diagnostic(code(raddle::no_build))]
    NoBuild { dir: PathBuf },
    #[error(
        "Project directory '{}' is not part of the build defined by settings '{root_name}'. If this is an unrelated build, it must have its own settings file.",
        .dir.display()
    )]
    #[diagnostic(code(raddle::outside_build))]
    OutsideBuild { dir: PathBuf, root_name: String },
    #[error(transparent)]
    #[diagnostic(code(raddle::root_name))]
    RootName(#[from] NameError),
    #[error("Could not set unknown property '{property}' for task '{task}' of type {}.", .task_type.qualified())]
    #[diagnostic(code(raddle::unknown_property))]
    UnknownProperty {
        task: Path,
        property: TaskProperty,
        task_type: TaskType,
    },
    #[error("Unresolved reference: {name}")]
    #[diagnostic(code(raddle::unresolved_reference))]
    UnresolvedReference {
        name: String,
        #[source_code]
        src: Source,
        #[label("not found")]
        span: SourceSpan,
    },
    #[error(
        "Plugin '{id}' is a core Gradle plugin, which cannot be specified with a version number. Such plugins are versioned as part of Gradle. Please remove the version number from the declaration."
    )]
    #[diagnostic(code(raddle::core_plugin_version))]
    CorePluginVersion {
        id: String,
        #[source_code]
        src: Source,
        #[label("requested here")]
        span: SourceSpan,
    },
    #[error("Plugin with id '{id}' not found.")]
    #[diagnostic(code(raddle::unknown_plugin))]
    UnknownPlugin {
        id: String,
        #[source_code]
        src: Source,
        #[label("applied here")]
        span: SourceSpan,
    },
    #[error("Cannot add task '{0}' as a task with that name already exists.")]
    #[diagnostic(code(raddle::duplicate_task))]
    DuplicateTask(Cow<'static, str>),
    #[error(
        "Calling {method}({value}) on {configuration} is not allowed.  This configuration's role was set upon creation and its usage should not be changed."
    )]
    #[diagnostic(code(raddle::locked_usage))]
    LockedUsage {
        method: &'static str,
        value: bool,
        configuration: String,
    },
    #[error("Cyclic extendsFrom from {child} and {parent} is not allowed. See existing hierarchy: [{hierarchy}]")]
    #[diagnostic(code(raddle::cyclic_configuration))]
    CyclicConfiguration {
        child: String,
        parent: String,
        hierarchy: String,
    },
    #[error(transparent)]
    #[diagnostic(code(raddle::catalog))]
    Catalog(#[from] CatalogError),
    #[error("'buildSrc' cannot be used as a project name as it is a reserved name")]
    #[diagnostic(code(raddle::reserved_name))]
    ReservedName,
    #[error(
        "Configuring project '{path}' without an existing directory is not allowed. The configured projectDirectory '{}' does not exist, can't be written to or is not a directory.",
        .dir.display()
    )]
    #[diagnostic(
        code(raddle::missing_project_dir),
        help("Make sure the project directory exists and is writable.")
    )]
    MissingProjectDir { path: Path, dir: PathBuf },
    #[error("{message}")]
    #[diagnostic(code(raddle::syntax))]
    Syntax {
        message: String,
        #[source_code]
        src: Source,
        #[label("here")]
        span: Option<SourceSpan>,
    },
    #[error(
        "Cannot create a MavenPublication because this type is not known to Publication container. Known types are: (None)"
    )]
    #[diagnostic(code(raddle::publishing))]
    PublicationType,
    #[error(
        "Could not get unknown property '{0}' for SoftwareComponent container of type org.gradle.api.internal.component.DefaultSoftwareComponentContainer."
    )]
    #[diagnostic(code(raddle::publishing))]
    UnknownComponent(&'static str),
    #[error("Publication name '{0}' is not valid for publication. Must match regex {IDENTIFIER_PATTERN}.")]
    #[diagnostic(code(raddle::publishing))]
    PublicationName(String),
    #[error("Repository name '{0}' is not valid for publication. Must match regex {IDENTIFIER_PATTERN}.")]
    #[diagnostic(code(raddle::publishing))]
    RepositoryName(String),
    #[error("Repository '{0}' cannot be published to: only file maven repositories and maven local are supported.")]
    #[diagnostic(code(raddle::publishing))]
    RemoteRepository(String),
    #[error("{reason}")]
    #[diagnostic(code(raddle::reference))]
    Reference {
        reason: ReferenceError,
        #[source_code]
        src: Source,
        #[label("referenced here")]
        span: SourceSpan,
    },
}

#[derive(Debug, Error)]
pub enum ReferenceError {
    #[error("A path must be specified!")]
    Empty,
    #[error("The root path is not a valid task path")]
    Root,
    #[error("Project with path '{0}' not found in build ':'.")]
    Project(Path),
    #[error("Task with name '{name}' not found in {project}.")]
    Task { name: String, project: String },
    #[error("Configuration with name '{0}' not found.")]
    Configuration(String),
    #[error(
        "A dependency was declared on configuration '{name}' of '{project}' but no variant with that configuration name exists."
    )]
    Unconsumable { name: String, project: String },
    #[error("Dependencies can not be declared against the `{0}` configuration.")]
    Undeclarable(String),
    #[error("Dependency constraints can not be declared against the `{0}` configuration.")]
    UnconstrainedConfiguration(String),
    #[error("Library '{0}' not found in version catalog 'libs'.")]
    Library(String),
    #[error("Bundle '{0}' not found in version catalog 'libs'.")]
    Bundle(String),
    #[error("A dependency constraint declares a 'module' or a 'library'.")]
    Constraint,
    #[error(transparent)]
    Notation(#[from] NotationError),
    #[error("Must specify version for target of dependency substitution")]
    Unversioned,
    #[error("Cannot declare module replacement that replaces self: {0}")]
    SelfReplacement(String),
    #[error("Cannot declare module replacement {0}")]
    ReplacementCycle(String),
    #[error("Invalid module component notation: {0} : must be a valid 3 part identifier, eg.: org.gradle:gradle:1.0")]
    ComponentNotation(String),
    #[error("Attribute '{0}' precedence has already been set.")]
    Precedence(String),
    #[error("Repository with name '{0}' not found.")]
    Repository(String),
}

#[derive(Debug, Error)]
#[error(
    "Supplied String module notation '{0}' is invalid. Example notations: 'org.gradle:gradle-core:2.2', 'org.mockito:mockito-core:1.9.5:javadoc'."
)]
pub struct NotationError(pub String);

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("Invalid catalog definition: In version catalog libs, version reference '{0}' doesn't exist.")]
    Version(String),
    #[error(
        "Invalid catalog definition: Alias definition '{alias}' is invalid: {element} for alias '{alias}' wasn't set."
    )]
    Alias { alias: String, element: &'static str },
    #[error(
        "Invalid catalog definition: In version catalog libs, on alias '{alias}' notation '{notation}' is not a valid dependency notation."
    )]
    Notation { alias: String, notation: String },
    #[error(
        "Invalid catalog definition: In version catalog libs, on alias '{alias}' module '{module}' is not a valid module notation."
    )]
    ModuleNotation { alias: String, module: String },
    #[error(
        "Invalid catalog definition: In version catalog libs, on alias '{alias}' notation '{notation}' is not a valid plugin notation."
    )]
    PluginNotation { alias: String, notation: String },
    #[error(
        "Invalid catalog definition: Alias definition '{alias}' is invalid: Id for plugin alias '{alias}' wasn't set."
    )]
    PluginId { alias: String },
    #[error(
        "Invalid catalog definition: In version catalog libs, a bundle with name '{bundle}' declares a dependency on '{library}' which doesn't exist."
    )]
    Bundle { bundle: String, library: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingValue {
    task_type: TaskType,
    property: TaskProperty,
}

impl MissingValue {
    pub(crate) const fn new(task_type: TaskType, property: TaskProperty) -> Self {
        Self { task_type, property }
    }

    pub(crate) const fn task_type(self) -> TaskType {
        self.task_type
    }

    pub fn describe(self, task: impl Display) -> impl Display {
        let Self { task_type, property } = self;
        fmt::from_fn(move |f| {
            writeln!(
                f,
                "A problem was found with the configuration of task '{task}' (type '{task_type}')."
            )?;
            writeln!(
                f,
                "  - Type '{}' property '{property}' doesn't have a configured value.",
                task_type.qualified()
            )?;
            writeln!(f, "    ")?;
            writeln!(
                f,
                "    Reason: This property isn't marked as optional and no value has been configured."
            )?;
            writeln!(f, "    ")?;
            writeln!(f, "    Possible solutions:")?;
            writeln!(f, "      1. Assign a value to '{property}'.")?;
            write!(f, "      2. Mark property '{property}' as optional.")
        })
    }
}
