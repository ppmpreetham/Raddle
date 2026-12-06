use bumpalo::{Bump, collections::Vec as ArenaVec};

use super::descriptor::{Coordinates, Exclude};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Atom<'a> {
    Group(&'a str),
    Module(&'a str),
    ModuleId(Coordinates<'a>),
}

impl Atom<'_> {
    fn excludes(self, module: Coordinates<'_>) -> bool {
        match self {
            Self::Group(group) => group == module.group,
            Self::Module(name) => name == module.name,
            Self::ModuleId(id) => id == module,
        }
    }

    fn covers(self, other: Self) -> bool {
        match (self, other) {
            (Self::Group(group), Self::ModuleId(id)) => group == id.group,
            (Self::Module(name), Self::ModuleId(id)) => name == id.name,
            (left, right) => left == right,
        }
    }

    fn intersect(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Group(group), Self::Module(name)) | (Self::Module(name), Self::Group(group)) => {
                Some(Self::ModuleId(Coordinates { group, name }))
            }
            (left, right) if left.covers(right) => Some(right),
            (left, right) => right.covers(left).then_some(left),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExcludeSpec<'a> {
    Everything,
    AnyOf(&'a [Atom<'a>]),
}

impl<'a> ExcludeSpec<'a> {
    pub const NOTHING: Self = Self::AnyOf(&[]);

    pub fn excludes(self, module: Coordinates<'_>) -> bool {
        match self {
            Self::Everything => true,
            Self::AnyOf(atoms) => atoms.iter().any(|atom| atom.excludes(module)),
        }
    }

    const fn atoms(self) -> &'a [Atom<'a>] {
        match self {
            Self::Everything => &[],
            Self::AnyOf(atoms) => atoms,
        }
    }
}

const fn atom<'a>(exclude: &Exclude<'a>) -> Option<Atom<'a>> {
    match (exclude.group, exclude.module) {
        (None, None) => None,
        (Some(group), None) => Some(Atom::Group(group)),
        (None, Some(name)) => Some(Atom::Module(name)),
        (Some(group), Some(name)) => Some(Atom::ModuleId(Coordinates { group, name })),
    }
}

pub struct Exclusions<'a> {
    arena: &'a Bump,
}

impl<'a> Exclusions<'a> {
    pub const fn new(arena: &'a Bump) -> Self {
        Self { arena }
    }

    pub fn exclude_any(&self, excludes: &[Exclude<'a>]) -> ExcludeSpec<'a> {
        if excludes.iter().any(|exclude| atom(exclude).is_none()) {
            return ExcludeSpec::Everything;
        }
        self.union(excludes.iter().filter_map(atom))
    }

    pub fn any_of(&self, one: ExcludeSpec<'a>, two: ExcludeSpec<'a>) -> ExcludeSpec<'a> {
        match (one, two) {
            (ExcludeSpec::Everything, _) | (_, ExcludeSpec::Everything) => ExcludeSpec::Everything,
            (one, two) if one == two || two == ExcludeSpec::NOTHING => one,
            (one, two) if one == ExcludeSpec::NOTHING => two,
            (one, two) => self.union(one.atoms().iter().chain(two.atoms()).copied()),
        }
    }

    pub fn all_of(&self, one: ExcludeSpec<'a>, two: ExcludeSpec<'a>) -> ExcludeSpec<'a> {
        match (one, two) {
            (ExcludeSpec::Everything, other) | (other, ExcludeSpec::Everything) => other,
            (one, two) if one == two => one,
            (one, two) => self.union(
                one.atoms()
                    .iter()
                    .flat_map(|&left| two.atoms().iter().filter_map(move |&right| left.intersect(right))),
            ),
        }
    }

    fn union(&self, atoms: impl Iterator<Item = Atom<'a>>) -> ExcludeSpec<'a> {
        let mut atoms = ArenaVec::from_iter_in(atoms, self.arena);
        atoms.sort_unstable();
        atoms.dedup();
        let mut kept = 0;
        (0..atoms.len()).for_each(|index| {
            let atom = atoms[index];
            if !atoms[..kept].iter().any(|known| known.covers(atom)) {
                atoms[kept] = atom;
                kept += 1;
            }
        });
        atoms.truncate(kept);
        ExcludeSpec::AnyOf(atoms.into_bump_slice())
    }
}
