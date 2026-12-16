//! INI files, in whichever of their many formats a program uses.

use std::fmt::Write as _;

use configparser::ini::IniDefault;
use rune::runtime::VmResult;
use rune::{Any, ContextError, Module, vm_panic};

use crate::arguments::Arguments;
use crate::error::Error;

/// The section of the keys above the first header.
const UNNAMED: &str = "";

/// How a program writes its INI files.
#[derive(Any)]
#[rune(item = ::ini)]
struct Format {
    syntax: IniDefault,
    spaces_around_separator: bool,
    blank_lines_between_sections: usize,
}

impl Format {
    #[rune::function(keep, path = Self::new)]
    fn new() -> Self {
        let mut syntax = IniDefault::default();
        UNNAMED.clone_into(&mut syntax.default_section);
        syntax.case_sensitive = true;
        Self {
            syntax,
            spaces_around_separator: false,
            blank_lines_between_sections: 0,
        }
    }

    #[rune::function(keep)]
    fn separators(mut self, separators: Arguments) -> VmResult<Self> {
        self.syntax.delimiters = rune::vm_try!(characters(separators));
        if self.syntax.delimiters.is_empty() {
            vm_panic!("an INI format needs a separator");
        }
        VmResult::Ok(self)
    }

    #[rune::function(keep)]
    fn comments(mut self, symbols: Arguments) -> VmResult<Self> {
        self.syntax.comment_symbols = rune::vm_try!(characters(symbols));
        VmResult::Ok(self)
    }

    #[rune::function(keep)]
    const fn inline_comments(mut self, allowed: bool) -> Self {
        self.syntax.enable_inline_comments = allowed;
        self
    }

    #[rune::function(keep)]
    const fn case_sensitive(mut self, sensitive: bool) -> Self {
        self.syntax.case_sensitive = sensitive;
        self
    }

    #[rune::function(keep)]
    const fn spaces_around_separator(mut self, spaces: bool) -> Self {
        self.spaces_around_separator = spaces;
        self
    }

    #[rune::function(keep)]
    const fn blank_lines_between_sections(mut self, lines: usize) -> Self {
        self.blank_lines_between_sections = lines;
        self
    }

    #[rune::function(keep)]
    fn parse(&self, text: &str) -> Result<Ini, Error> {
        Ini::parse(self.syntax.clone(), text)
    }

    /// Reads back what it wrote, as INI has no way to escape what a format gives a meaning to.
    #[rune::function(keep)]
    fn text(&self, ini: &Ini) -> Result<String, Error> {
        let symbol = self.syntax.delimiters[0];
        let separator = if self.spaces_around_separator {
            format!(" {symbol} ")
        } else {
            symbol.to_string()
        };
        let sections = ini.0.get_map_ref();
        let unnamed = sections.get_key_value(UNNAMED);
        let named = sections.iter().filter(|(section, _)| *section != UNNAMED);
        let mut text = String::new();
        for (section, keys) in unnamed.into_iter().chain(named) {
            if !text.is_empty() {
                text.push_str(&"\n".repeat(self.blank_lines_between_sections));
            }
            if section != UNNAMED {
                let _ = writeln!(text, "[{section}]");
            }
            for (key, value) in keys {
                let line = value
                    .as_ref()
                    .map_or_else(|| key.clone(), |value| format!("{key}{separator}{value}"));
                let _ = writeln!(text, "{}", line.trim_end_matches(' '));
            }
        }

        let mut syntax = self.syntax.clone();
        syntax.case_sensitive = ini.0.defaults().case_sensitive;
        let written = Ini::parse(syntax, &text)?;
        let written = written.0.get_map_ref();
        for (section, keys) in sections {
            if section != UNNAMED && !written.contains_key(section) {
                return Err(Error::IniSection(section.clone()));
            }
            for (key, value) in keys {
                if written.get(section).and_then(|keys| keys.get(key)) != Some(value) {
                    return Err(Error::IniKey {
                        section: section.clone(),
                        key: key.clone(),
                    });
                }
            }
        }
        Ok(text)
    }
}

/// The symbols a script gives as strings of one character.
fn characters(symbols: Arguments) -> VmResult<Vec<char>> {
    let mut characters = Vec::new();
    for symbol in symbols.0 {
        match symbol.parse() {
            Ok(character) => characters.push(character),
            Err(_) => vm_panic!(format!("{symbol:?} is not a single character")),
        }
    }
    VmResult::Ok(characters)
}

/// The sections of an INI file, with their keys and values.
#[derive(Any)]
#[rune(item = ::ini)]
struct Ini(configparser::ini::Ini);

impl Ini {
    fn parse(syntax: IniDefault, text: &str) -> Result<Self, Error> {
        let mut ini = configparser::ini::Ini::new_from_defaults(syntax);
        ini.read(text.to_owned()).map_err(Error::Ini)?;
        Ok(Self(ini))
    }

    #[rune::function(keep)]
    fn sections(&self) -> Vec<String> {
        let mut sections = self.0.sections();
        sections.retain(|section| section != UNNAMED);
        sections
    }

    #[rune::function(keep)]
    fn keys(&self, section: &str) -> Vec<String> {
        self.0
            .get_map_ref()
            .get(&self.name(section))
            .map_or_default(|keys| keys.keys().cloned().collect())
    }

    #[rune::function(keep)]
    fn get(&self, section: &str, key: &str) -> Option<String> {
        self.0.get(section, key)
    }

    #[rune::function(keep)]
    fn set(&mut self, section: &str, key: &str, value: &str) {
        self.0.setstr(section, key, Some(value));
    }

    /// Not `remove_key` of configparser, which moves the last key into the gap.
    #[rune::function(keep)]
    fn remove(&mut self, section: &str, key: &str) {
        let (section, key) = (self.name(section), self.name(key));
        if let Some(keys) = self.0.get_mut_map().get_mut(&section) {
            keys.shift_remove(&key);
        }
    }

    /// Not that of configparser, which moves the last section into the gap.
    #[rune::function(keep)]
    fn remove_section(&mut self, section: &str) {
        let section = self.name(section);
        self.0.get_mut_map().shift_remove(&section);
    }

    /// A section or key as the file's case sensitivity has it.
    fn name(&self, name: &str) -> String {
        if self.0.defaults().case_sensitive {
            name.to_owned()
        } else {
            name.to_lowercase()
        }
    }
}

/// INI files.
#[rune::module(::ini)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<Format>()?;
    module.function_meta(Format::new__meta)?;
    module.function_meta(Format::separators__meta)?;
    module.function_meta(Format::comments__meta)?;
    module.function_meta(Format::inline_comments__meta)?;
    module.function_meta(Format::case_sensitive__meta)?;
    module.function_meta(Format::spaces_around_separator__meta)?;
    module.function_meta(Format::blank_lines_between_sections__meta)?;
    module.function_meta(Format::parse__meta)?;
    module.function_meta(Format::text__meta)?;
    module.ty::<Ini>()?;
    module.function_meta(Ini::sections__meta)?;
    module.function_meta(Ini::keys__meta)?;
    module.function_meta(Ini::get__meta)?;
    module.function_meta(Ini::set__meta)?;
    module.function_meta(Ini::remove__meta)?;
    module.function_meta(Ini::remove_section__meta)?;
    Ok(module)
}
