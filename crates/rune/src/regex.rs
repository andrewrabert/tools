//! Regular expressions.

use rune::runtime::VmResult;
use rune::{Any, ContextError, Module, vm_panic};

use crate::error::Error;

#[derive(Any)]
#[rune(item = ::regex)]
struct Regex(regex::Regex);

impl Regex {
    #[rune::function(keep, path = Self::new)]
    fn new(pattern: &str) -> Result<Self, Error> {
        Ok(Self(regex::Regex::new(pattern)?))
    }

    #[rune::function(keep)]
    fn is_match(&self, text: &str) -> bool {
        self.0.is_match(text)
    }

    #[rune::function(keep)]
    fn find(&self, text: &str) -> Option<String> {
        self.0.find(text).map(|found| found.as_str().to_owned())
    }

    #[rune::function(keep)]
    fn find_all(&self, text: &str) -> Vec<String> {
        self.0
            .find_iter(text)
            .map(|found| found.as_str().to_owned())
            .collect()
    }

    #[rune::function(keep)]
    fn captures(&self, text: &str) -> Option<Captures> {
        self.0.captures(text).map(|captures| Captures {
            groups: self
                .0
                .capture_names()
                .zip(captures.iter())
                .map(|(name, group)| Group {
                    name: name.map(str::to_owned),
                    text: group.map(|group| group.as_str().to_owned()),
                })
                .collect(),
        })
    }

    #[rune::function(keep)]
    fn replace_all(&self, text: &str, replacement: &str) -> String {
        self.0.replace_all(text, replacement).into_owned()
    }

    #[rune::function(keep)]
    fn split(&self, text: &str) -> Vec<String> {
        self.0.split(text).map(str::to_owned).collect()
    }
}

/// What the groups of a regular expression matched.
#[derive(Any)]
#[rune(item = ::regex)]
struct Captures {
    groups: Vec<Group>,
}

struct Group {
    name: Option<String>,
    /// Absent for a group that took no part in the match.
    text: Option<String>,
}

impl Captures {
    #[rune::function(keep)]
    fn group(&self, number: usize) -> VmResult<Option<String>> {
        match self.groups.get(number) {
            Some(group) => VmResult::Ok(group.text.clone()),
            None => vm_panic!(format!("the regex has no group {number}")),
        }
    }

    #[rune::function(keep)]
    fn named(&self, name: &str) -> VmResult<Option<String>> {
        match self
            .groups
            .iter()
            .find(|group| group.name.as_deref() == Some(name))
        {
            Some(group) => VmResult::Ok(group.text.clone()),
            None => vm_panic!(format!("the regex has no group named {name:?}")),
        }
    }
}

/// Regular expressions.
#[rune::module(::regex)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<Regex>()?;
    module.function_meta(Regex::new__meta)?;
    module.function_meta(Regex::is_match__meta)?;
    module.function_meta(Regex::find__meta)?;
    module.function_meta(Regex::find_all__meta)?;
    module.function_meta(Regex::captures__meta)?;
    module.function_meta(Regex::replace_all__meta)?;
    module.function_meta(Regex::split__meta)?;
    module.ty::<Captures>()?;
    module.function_meta(Captures::group__meta)?;
    module.function_meta(Captures::named__meta)?;
    Ok(module)
}
