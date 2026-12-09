use super::{
    Addition, AttributeValue, CapabilityRules, CapabilityRulesFile, ComponentDetails, ComponentFile, ComponentRule,
    DependencyRules, DependencyRulesFile, FileRuleFile, FileRules, FilesRulesFile, IndexMap, MODULE_SEPARATOR,
    Modification, ModificationFile, Module, ModulePattern, NotationError, PlatformOwner, Reference, RuleDependency,
    RuleDependencyFile, RuleDependencyTable, Unresolved, VariantRule, VariantRuleFile, VersionConstraint, WILDCARD,
    coordinates,
};

fn invalid(key: &Reference, notation: &str) -> Unresolved {
    Unresolved {
        reason: NotationError(notation.to_owned()).into(),
        span: key.span().into(),
    }
}

pub(super) fn pattern(key: &Reference, notation: &str) -> Result<ModulePattern, Unresolved> {
    if notation == WILDCARD {
        return Ok(ModulePattern {
            group: None,
            name: None,
        });
    }
    let mut parts = notation.split(MODULE_SEPARATOR).map(str::trim);
    let (Some(group), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(invalid(key, notation));
    };
    if group.is_empty() || name.is_empty() {
        return Err(invalid(key, notation));
    }
    let part = |part: &str| (part != WILDCARD).then(|| part.to_owned());
    Ok(ModulePattern {
        group: part(group),
        name: part(name),
    })
}

fn module<'n>(key: &Reference, notation: &'n str) -> Result<(Module, Option<&'n str>), Unresolved> {
    let mut parts = notation.split(MODULE_SEPARATOR).map(str::trim);
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(group), Some(name), version, None)
            if !group.is_empty() && !name.is_empty() && version.is_none_or(|version| !version.is_empty()) =>
        {
            Ok((Module::new(group.to_owned(), name.to_owned()), version))
        }
        _ => Err(invalid(key, notation)),
    }
}

fn attributes(attributes: IndexMap<String, AttributeValue>) -> Vec<(String, AttributeValue)> {
    attributes.into_iter().collect()
}

fn dependency(key: &Reference, file: RuleDependencyFile) -> Result<RuleDependency, Unresolved> {
    let table = match file {
        RuleDependencyFile::Notation(module) => RuleDependencyTable {
            module,
            version: None,
            attributes: IndexMap::new(),
            endorse_strict_versions: false,
        },
        RuleDependencyFile::Table(table) => table,
    };
    let (module, version) = module(key, &table.module)?;
    let declared = match version {
        Some(version) => VersionConstraint::parse(version).ok_or_else(|| invalid(key, &table.module))?,
        None => VersionConstraint::default(),
    };
    Ok(RuleDependency {
        module,
        version: match table.version {
            Some(rich) => declared.configured(&rich),
            None => declared,
        },
        attributes: attributes(table.attributes),
        endorse: table.endorse_strict_versions,
    })
}

fn modification(key: &Reference, file: ModificationFile) -> Result<Modification, Unresolved> {
    Ok(Modification {
        pattern: pattern(key, &file.module)?,
        version: file.version,
        attributes: attributes(file.attributes),
        endorse: file.endorse_strict_versions,
    })
}

fn dependency_rules(key: &Reference, file: DependencyRulesFile) -> Result<DependencyRules, Unresolved> {
    Ok(DependencyRules {
        remove: file
            .remove
            .iter()
            .map(|notation| pattern(key, notation))
            .collect::<Result<_, _>>()?,
        modify: file
            .modify
            .into_iter()
            .map(|file| modification(key, file))
            .collect::<Result<_, _>>()?,
        add: file
            .add
            .into_iter()
            .map(|file| dependency(key, file))
            .collect::<Result<_, _>>()?,
    })
}

fn capability_rules(key: &Reference, file: &CapabilityRulesFile) -> Result<CapabilityRules, Unresolved> {
    let removed = |notation: &String| match module(key, notation)? {
        (module, None) => Ok(module),
        (_, Some(_)) => Err(invalid(key, notation)),
    };
    let added = |notation: &String| match module(key, notation)? {
        (module, Some(version)) => Ok((module, version.to_owned())),
        (_, None) => Err(invalid(key, notation)),
    };
    Ok(CapabilityRules {
        remove: file.remove.iter().map(removed).collect::<Result<_, _>>()?,
        add: file.add.iter().map(added).collect::<Result<_, _>>()?,
    })
}

fn file_rules(file: FilesRulesFile) -> FileRules {
    FileRules {
        remove_all: file.remove_all,
        add: file
            .add
            .into_iter()
            .map(|file| match file {
                FileRuleFile::Name(name) => (name, None),
                FileRuleFile::Table { name, url } => (name, Some(url)),
            })
            .collect(),
    }
}

fn variant(key: &Reference, file: VariantRuleFile) -> Result<VariantRule, Unresolved> {
    Ok(VariantRule {
        name: file.name,
        addition: file.addition.map(|addition| Addition {
            base: addition.base,
            lenient: addition.lenient,
        }),
        attributes: attributes(file.attributes),
        capabilities: capability_rules(key, &file.capabilities)?,
        dependencies: dependency_rules(key, file.dependencies)?,
        constraints: dependency_rules(key, file.constraints)?,
        files: file_rules(file.files),
    })
}

fn rule(key: &Reference, file: ComponentFile) -> Result<ComponentRule, Unresolved> {
    let owners = file
        .belongs_to
        .into_iter()
        .map(|owner| {
            coordinates(&owner.platform).map(|(platform, version)| PlatformOwner {
                platform,
                version,
                is_virtual: owner.is_virtual,
            })
        })
        .collect::<Result<_, _>>()?;
    let variants = file
        .variants
        .into_iter()
        .map(|file| variant(key, file))
        .collect::<Result<_, _>>()?;
    Ok(ComponentRule {
        pattern: pattern(key, key.get_ref())?,
        owners,
        details: ComponentDetails {
            changing: file.changing,
            status: file.status,
            status_scheme: file.status_scheme,
            attributes: attributes(file.attributes),
            variants,
        },
    })
}

pub fn components(components: IndexMap<Reference, ComponentFile>) -> Result<Vec<ComponentRule>, Unresolved> {
    components.into_iter().map(|(key, file)| rule(&key, file)).collect()
}
