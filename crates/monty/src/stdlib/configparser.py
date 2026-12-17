"""Python's configparser, as far as RawConfigParser without options goes.

Monty has no exceptions of one's own, so all errors are a ValueError.
"""

import re

DEFAULTSECT = "DEFAULT"

Error = ValueError
NoSectionError = ValueError
DuplicateSectionError = ValueError
DuplicateOptionError = ValueError
NoOptionError = ValueError
ParsingError = ValueError
MissingSectionHeaderError = ValueError
InvalidWriteError = ValueError

SECTION = re.compile(r"\[(?P<header>.+)\]")
OPTION = re.compile(r"(?P<option>.*?)\s*(?:(?P<vi>=|:)\s*(?P<value>.*))$")
UNSET = ("unset",)


class RawConfigParser:
    def __init__(self):
        self._sections = {}
        self._defaults = {}

    def optionxform(self, optionstr):
        return optionstr.lower()

    def defaults(self):
        return self._defaults

    def sections(self):
        return list(self._sections)

    def has_section(self, section):
        return section in self._sections

    def add_section(self, section):
        if section == DEFAULTSECT:
            raise ValueError(f"Invalid section name: {section!r}")
        if section in self._sections:
            raise DuplicateSectionError(f"Section {section!r} already exists")
        self._sections[section] = {}

    def remove_section(self, section):
        existed = section in self._sections
        self._sections.pop(section, None)
        return existed

    def options(self, section):
        if section not in self._sections:
            raise NoSectionError(f"No section: {section!r}")
        return list({**self._sections[section], **self._defaults})

    def has_option(self, section, option):
        option = self.optionxform(option)
        if not section or section == DEFAULTSECT:
            return option in self._defaults
        if section not in self._sections:
            return False
        return option in self._sections[section] or option in self._defaults

    def get(self, section, option, *, fallback=UNSET):
        if section != DEFAULTSECT and section not in self._sections:
            if fallback is not UNSET:
                return fallback
            raise NoSectionError(f"No section: {section!r}")
        options = {**self._defaults, **self._sections.get(section, {})}
        name = self.optionxform(option)
        if name in options:
            return options[name]
        if fallback is not UNSET:
            return fallback
        raise NoOptionError(f"No option {name!r} in section: {section!r}")

    def set(self, section, option, value=None):
        if not section or section == DEFAULTSECT:
            options = self._defaults
        elif section in self._sections:
            options = self._sections[section]
        else:
            raise NoSectionError(f"No section: {section!r}")
        options[self.optionxform(option)] = value

    def read_string(self, string, source="<string>"):
        options = None
        option = None
        indent = 0
        seen = set()
        mistakes = []
        read = []
        lines = [f"{line}\n" for line in string.split("\n")]
        lines[-1] = lines[-1].removesuffix("\n")
        for number, line in enumerate(lines, start=1):
            text = line.strip()
            if text.startswith(("#", ";")):
                continue
            if not text:
                if option:
                    options[option].append("")
                continue
            line_indent = len(line) - len(line.lstrip())
            if option and line_indent > indent:
                options[option].append(text)
                continue
            indent = line_indent
            header = SECTION.match(text)
            if header:
                section = header.group("header")
                if section in seen:
                    raise DuplicateSectionError(
                        f"While reading from {source!r} [line {number:2d}]: "
                        f"section {section!r} already exists"
                    )
                if section == DEFAULTSECT:
                    options = self._defaults
                else:
                    seen.add(section)
                    options = self._sections.setdefault(section, {})
                option = None
                continue
            if options is None:
                raise MissingSectionHeaderError(
                    "File contains no section headers.\n"
                    f"file: {source!r}, line: {number}\n{line!r}"
                )
            pair = OPTION.match(text)
            if not pair or not pair.group("option"):
                mistakes.append(f"\n\t[line {number:2d}]: {line!r}")
            if not pair:
                continue
            option = self.optionxform(pair.group("option").rstrip())
            if (section, option) in seen:
                raise DuplicateOptionError(
                    f"While reading from {source!r} [line {number:2d}]: "
                    f"option {option!r} in section {section!r} already exists"
                )
            seen.add((section, option))
            options[option] = [pair.group("value").strip()]
            read.append((options, option))
        for options, option in read:
            options[option] = "\n".join(options[option]).rstrip()
        if mistakes:
            raise ParsingError(
                f"Source contains parsing errors: {source!r}"
                + "".join(mistakes)
            )

    def write(self, fp, space_around_delimiters=True):
        delimiter = " = " if space_around_delimiters else "="
        sections = list(self._sections.items())
        if self._defaults:
            sections.insert(0, (DEFAULTSECT, self._defaults))
        for section, options in sections:
            fp.write(f"[{section}]\n")
            for option, value in options.items():
                if SECTION.match(option) or "=" in option or ":" in option:
                    raise InvalidWriteError(f"Cannot write key {option}")
                text = str(value).replace("\r\n", "\n").replace("\r", "\n")
                text = text.replace("\n", "\n\t")
                fp.write(f"{option}{delimiter}{text}\n")
            fp.write("\n")
