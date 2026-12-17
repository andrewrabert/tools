//! INI files, in whichever of their many formats a program uses.

use std::fmt::Write as _;

use configparser::ini::IniDefault;
use rhai::Array;
// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

use crate::arguments::Arguments;
use crate::error::Error;

/// The section of the keys above the first header.
const UNNAMED: &str = "";

/// How a program writes its INI files.
#[derive(Clone)]
pub struct Format {
    syntax: IniDefault,
    spaces_around_separator: bool,
    blank_lines_between_sections: usize,
}

impl Format {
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

    /// Reads back what it wrote, as INI has no way to escape what a format gives a meaning to.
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
fn characters(symbols: Array) -> Result<Vec<char>, Error> {
    let Arguments(symbols) = Arguments::try_from(symbols)?;
    symbols
        .into_iter()
        .map(|symbol| symbol.parse().map_err(|_| Error::NotACharacter(symbol)))
        .collect()
}

/// The sections of an INI file, with their keys and values.
#[derive(Clone)]
pub struct Ini(configparser::ini::Ini);

impl Ini {
    fn parse(syntax: IniDefault, text: &str) -> Result<Self, Error> {
        let mut ini = configparser::ini::Ini::new_from_defaults(syntax);
        ini.read(text.to_owned()).map_err(Error::Ini)?;
        Ok(Self(ini))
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

/// INI files, in the format a program writes them.
#[export_module]
pub mod functions {
    use rhai::Array;
    use rhai::INT;

    use super::{UNNAMED, characters};
    use crate::error::Error;

    /// How a program writes its INI files.
    pub type IniFormat = super::Format;
    /// The sections of an INI file, with their keys and values.
    pub type Ini = super::Ini;

    /// = as the separator, # and ; as comments, case sensitive, no spaces nor blank lines.
    pub fn format() -> IniFormat {
        IniFormat::new()
    }

    /// The symbols between a key and its value, of which the first is written.
    #[rhai_fn(global, pure, return_raw)]
    pub fn separators(
        format: &mut IniFormat,
        separators: Array,
    ) -> Result<IniFormat, Box<EvalAltResult>> {
        let mut format = format.clone();
        format.syntax.delimiters = characters(separators)?;
        if format.syntax.delimiters.is_empty() {
            return Err(Error::NoSeparator.into());
        }
        Ok(format)
    }

    /// The symbols a comment line starts with.
    #[rhai_fn(global, pure, return_raw)]
    pub fn comments(
        format: &mut IniFormat,
        symbols: Array,
    ) -> Result<IniFormat, Box<EvalAltResult>> {
        let mut format = format.clone();
        format.syntax.comment_symbols = characters(symbols)?;
        Ok(format)
    }

    /// Whether a comment can follow a value on its line.
    #[rhai_fn(global, pure)]
    pub fn inline_comments(format: &mut IniFormat, allowed: bool) -> IniFormat {
        let mut format = format.clone();
        format.syntax.enable_inline_comments = allowed;
        format
    }

    /// Whether sections and keys keep their case.
    #[rhai_fn(global, pure)]
    pub fn case_sensitive(format: &mut IniFormat, sensitive: bool) -> IniFormat {
        let mut format = format.clone();
        format.syntax.case_sensitive = sensitive;
        format
    }

    #[rhai_fn(global, pure)]
    pub fn spaces_around_separator(format: &mut IniFormat, spaces: bool) -> IniFormat {
        let mut format = format.clone();
        format.spaces_around_separator = spaces;
        format
    }

    #[rhai_fn(global, pure, return_raw)]
    pub fn blank_lines_between_sections(
        format: &mut IniFormat,
        lines: INT,
    ) -> Result<IniFormat, Box<EvalAltResult>> {
        let mut format = format.clone();
        format.blank_lines_between_sections =
            usize::try_from(lines).map_err(|_| Error::ValueCount(lines))?;
        Ok(format)
    }

    #[rhai_fn(global, pure, return_raw)]
    pub fn parse(format: &mut IniFormat, text: &str) -> Result<Ini, Box<EvalAltResult>> {
        Ok(Ini::parse(format.syntax.clone(), text)?)
    }

    /// The text of the file; throws when the format cannot write what it holds so it reads back.
    #[rhai_fn(global, pure, return_raw)]
    pub fn text(format: &mut IniFormat, ini: Ini) -> Result<String, Box<EvalAltResult>> {
        Ok(format.text(&ini)?)
    }

    /// The named sections, in the order of the file.
    #[rhai_fn(global, pure)]
    pub fn sections(ini: &mut Ini) -> Array {
        ini.0
            .sections()
            .into_iter()
            .filter(|section| section != UNNAMED)
            .map(Dynamic::from)
            .collect()
    }

    /// The keys of the section, "" for those above the first header.
    #[rhai_fn(global, pure)]
    pub fn keys(ini: &mut Ini, section: &str) -> Array {
        let section = ini.name(section);
        ini.0
            .get_map_ref()
            .get(&section)
            .map_or_else(Array::new, |keys| {
                keys.keys().cloned().map(Dynamic::from).collect()
            })
    }

    /// The value, or () when the section has no such key.
    #[rhai_fn(global, pure)]
    pub fn get(ini: &mut Ini, section: &str, key: &str) -> Dynamic {
        ini.0.get(section, key).map_or(Dynamic::UNIT, Dynamic::from)
    }

    #[rhai_fn(global)]
    pub fn set(ini: &mut Ini, section: &str, key: &str, value: &str) {
        ini.0.setstr(section, key, Some(value));
    }

    #[rhai_fn(global)]
    pub fn remove(ini: &mut Ini, section: &str, key: &str) {
        // Not `remove_key` of configparser, which moves the last key into the gap.
        let (section, key) = (ini.name(section), ini.name(key));
        if let Some(keys) = ini.0.get_mut_map().get_mut(&section) {
            keys.shift_remove(&key);
        }
    }

    #[rhai_fn(global)]
    pub fn remove_section(ini: &mut Ini, section: &str) {
        // Not that of configparser, which moves the last section into the gap.
        let section = ini.name(section);
        ini.0.get_mut_map().shift_remove(&section);
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
