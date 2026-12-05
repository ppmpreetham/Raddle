use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

use enum_map::{Enum, EnumMap};
use itertools::Itertools;
use regex::Regex;
use smallvec::SmallVec;

static CAMEL_CASE_BOUNDARY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"((^|[[:punct:]])\p{Lowercase}+)|((\p{Uppercase}|[0-9])\p{Lowercase}*)")
        .expect("constant pattern is valid")
});

static KEBAB_CASE_BOUNDARY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"((^|[[:punct:]])\p{Lowercase}+)|(\p{Uppercase}\p{Lowercase}*)").expect("constant pattern is valid")
});

const CAMEL_CASE_TRAILING: &str = r"\p{Lowercase}*";
const KEBAB_CASE_TRAILING: &str = r"[\p{Lowercase}0-9]*";
const KEBAB_CASE_PREFIX_TRAILING: &str = r"[\p{Lowercase}0-9-]*";
const MAX_DISTANCE: usize = 3;

#[derive(Debug, Clone, Copy, Enum)]
enum Kind {
    CaseInsensitive,
    CamelCase,
    Prefix,
    CaseInsensitivePrefix,
    KebabCase,
    KebabCasePrefix,
}

#[derive(Debug)]
pub enum Mismatch<'a> {
    Ambiguous(BTreeSet<&'a str>),
    NotFound(BTreeSet<&'a str>),
}

impl Mismatch<'_> {
    pub fn describe(&self, item: &str, pattern: &str, container: &str) -> String {
        match self {
            Self::Ambiguous(names) => format!(
                "{item} '{pattern}' is ambiguous in {container}. Candidates are: {}.",
                quoted(names)
            ),
            Self::NotFound(names) if names.is_empty() => format!("{item} '{pattern}' not found in {container}."),
            Self::NotFound(names) => format!(
                "{item} '{pattern}' not found in {container}. Some candidates are: {}.",
                quoted(names)
            ),
        }
    }
}

pub struct NameMatcher<'p> {
    pattern: &'p str,
    folded: Folded,
    regexes: EnumMap<Kind, Regex>,
}

type Folded = SmallVec<[char; 64]>;

impl<'p> NameMatcher<'p> {
    pub fn new(pattern: &'p str) -> Result<Self, regex::Error> {
        let (camel, kebab) = (camel_case(pattern), kebab_case(pattern));
        let regexes = EnumMap::try_from_fn(|kind| {
            Regex::new(&match kind {
                Kind::CaseInsensitive => format!("(?i)^{}$", regex::escape(pattern)),
                Kind::CamelCase => format!("^(?:{camel})$"),
                Kind::Prefix => format!("^(?:{camel})"),
                Kind::CaseInsensitivePrefix => format!("(?i)^(?:{camel})"),
                Kind::KebabCase => format!("^(?:{kebab})$"),
                Kind::KebabCasePrefix => format!("^(?:{kebab}){KEBAB_CASE_PREFIX_TRAILING}$"),
            })
        })?;
        Ok(Self {
            pattern,
            folded: fold(pattern),
            regexes,
        })
    }

    pub fn find<'a, T: Copy>(&self, items: impl IntoIterator<Item = (&'a str, T)>) -> Result<T, Mismatch<'a>> {
        let items = items.into_iter().collect::<BTreeMap<_, _>>();
        if let Some(&item) = items.get(self.pattern) {
            return Ok(item);
        }
        if self.pattern.is_empty() {
            return Err(Mismatch::NotFound(BTreeSet::new()));
        }
        let mut found = EnumMap::<Kind, BTreeSet<&str>>::default();
        let mut close = BTreeSet::new();
        items.keys().for_each(|&name| {
            let mut kinds = self
                .regexes
                .iter()
                .filter(|(_, regex)| regex.is_match(name))
                .map(|(kind, _)| kind)
                .peekable();
            if kinds.peek().is_none() && self.is_close(name) {
                close.insert(name);
            }
            kinds.for_each(|kind| {
                found[kind].insert(name);
            });
        });
        let matches = best(&found);
        if let Ok(name) = matches.iter().exactly_one()
            && let Some(&item) = items.get(name)
        {
            return Ok(item);
        }
        Err(if matches.is_empty() {
            Mismatch::NotFound(close)
        } else {
            Mismatch::Ambiguous(matches)
        })
    }

    fn is_close(&self, name: &str) -> bool {
        let limit = (self.pattern.chars().count() / 2).min(MAX_DISTANCE);
        strsim::generic_levenshtein(&self.folded, &fold(name)) <= limit
    }
}

fn fold(text: &str) -> Folded {
    text.chars().flat_map(char::to_uppercase).collect()
}

fn best<'a>(found: &EnumMap<Kind, BTreeSet<&'a str>>) -> BTreeSet<&'a str> {
    let non_empty = |kind: &Kind| !found[*kind].is_empty();
    let kebab = [Kind::KebabCase, Kind::KebabCasePrefix].into_iter().find(non_empty);
    let camel = [Kind::CaseInsensitive, Kind::CamelCase, Kind::Prefix]
        .into_iter()
        .find(non_empty)
        .or_else(|| kebab.is_none().then_some(Kind::CaseInsensitivePrefix));
    camel
        .into_iter()
        .chain(kebab)
        .flat_map(|kind| found[kind].iter().copied())
        .collect()
}

fn camel_case(pattern: &str) -> String {
    words(pattern, &CAMEL_CASE_BOUNDARY, |_, word| {
        format!("{}{CAMEL_CASE_TRAILING}", regex::escape(word))
    })
}

fn kebab_case(pattern: &str) -> String {
    words(pattern, &KEBAB_CASE_BOUNDARY, |start, word| {
        let separator = if start > 0 { "-" } else { "" };
        format!(
            "{separator}{}{KEBAB_CASE_TRAILING}",
            regex::escape(&word.to_lowercase())
        )
    })
}

fn words(pattern: &str, boundary: &Regex, word: impl Fn(usize, &str) -> String) -> String {
    let (mut regex, end) = boundary
        .find_iter(pattern)
        .fold((String::new(), 0), |(mut regex, end), found| {
            regex.push_str(&regex::escape(&pattern[end..found.start()]));
            regex.push_str(&word(end, found.as_str()));
            (regex, found.end())
        });
    regex.push_str(&regex::escape(&pattern[end..]));
    regex
}

fn quoted(names: &BTreeSet<&str>) -> String {
    names
        .iter()
        .format_with(", ", |name, f| f(&format_args!("'{name}'")))
        .to_string()
}

#[cfg(test)]
mod tests {
    use itertools::Itertools;
    use raddle_testing::insta::assert_snapshot;

    use super::NameMatcher;

    const CASES: [(&str, &[&str]); 12] = [
        ("build", &["build", "buildAll"]),
        ("cJ", &["compileJava", "clean"]),
        ("cJa", &["compileJava", "compileJar"]),
        ("comJ", &["compileJava", "compile"]),
        ("c-j", &["compile-java", "clean"]),
        ("cJ", &["compile-java"]),
        ("BUILD", &["build"]),
        ("bui", &["build"]),
        ("c", &["clean", "compile"]),
        ("biuld", &["build"]),
        ("tR", &["testRuntime", "test-runtime"]),
        ("a1", &["a1b", "a10"]),
    ];

    #[test]
    fn matches_like_gradle() {
        let table = CASES
            .iter()
            .map(|(pattern, names)| {
                let outcome = NameMatcher::new(pattern)
                    .expect("pattern compiles")
                    .find(names.iter().map(|&name| (name, name)))
                    .map_or_else(
                        |mismatch| mismatch.describe("Task", pattern, "root project 'r'"),
                        str::to_owned,
                    );
                format!("{pattern} in {names:?} -> {outcome}")
            })
            .join("\n");
        assert_snapshot!(table);
    }
}
