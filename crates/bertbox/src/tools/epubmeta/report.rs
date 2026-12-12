use std::collections::BTreeMap;
use std::fmt::{self, Display, Formatter};
use std::path::Path;

use anyhow::Result;

use crate::tools::epubmeta::opf::{
    Date, DateEvent, ElementId, PackageDocument, PackageVersion, Term,
};

pub struct Report {
    version: PackageVersion,
    unique_identifier: ElementId,
    identifiers: Vec<Identifier>,
    titles: Vec<Title>,
    languages: Vec<String>,
    contributors: Vec<Agent>,
    creators: Vec<Agent>,
    dates: BTreeMap<DateEvent, String>,
    sources: Vec<Source>,
    r#type: Option<String>,
    coverages: Vec<String>,
    descriptions: Vec<Description>,
    formats: Vec<String>,
    publishers: Vec<String>,
    relations: Vec<String>,
    rights: Vec<String>,
    subjects: Vec<String>,
}

impl Report {
    pub fn read(epub: &Path) -> Result<Self> {
        Ok(Report::from(PackageDocument::read(epub)?))
    }
}

impl From<PackageDocument> for Report {
    fn from(package: PackageDocument) -> Self {
        let mut report = Report {
            version: package.package.version,
            unique_identifier: package.package.unique_identifier,
            identifiers: Vec::new(),
            titles: Vec::new(),
            languages: Vec::new(),
            contributors: Vec::new(),
            creators: Vec::new(),
            dates: BTreeMap::new(),
            sources: Vec::new(),
            r#type: None,
            coverages: Vec::new(),
            descriptions: Vec::new(),
            formats: Vec::new(),
            publishers: Vec::new(),
            relations: Vec::new(),
            rights: Vec::new(),
            subjects: Vec::new(),
        };
        for element in package.dublin_core_elements {
            let refined = package.refinements.of(element.id.as_ref());
            match element.term {
                Term::Identifier => report.identifiers.push(Identifier {
                    identifier_type: refined
                        .identifier_type
                        .as_ref()
                        .map(|identifier_type| identifier_type.text.clone()),
                    scheme: element.scheme.or_else(|| {
                        refined
                            .identifier_type
                            .as_ref()
                            .map(|identifier_type| identifier_type.scheme.clone())
                    }),
                    id: element.id,
                    text: element.text,
                }),
                Term::Title => report.titles.push(Title {
                    lang: element.lang,
                    title_type: refined.title_type.clone(),
                    display_seq: refined.display_seq,
                    text: element.text,
                }),
                Term::Language => report.languages.push(element.text),
                Term::Contributor | Term::Creator => {
                    let creator = Agent {
                        role: element.role.or_else(|| refined.role.clone()),
                        file_as: element.file_as.or_else(|| refined.file_as.clone()),
                        display_seq: refined.display_seq,
                        text: element.text,
                    };
                    match element.term {
                        Term::Creator => report.creators.push(creator),
                        _ => report.contributors.push(creator),
                    }
                }
                Term::Date(event) => {
                    report.dates.insert(event, element.text);
                }
                Term::Source => report.sources.push(Source {
                    identifier_type: refined
                        .identifier_type
                        .as_ref()
                        .map(|identifier_type| identifier_type.text.clone()),
                    scheme: refined
                        .identifier_type
                        .as_ref()
                        .map(|identifier_type| identifier_type.scheme.clone()),
                    source_of: refined.source_of.clone(),
                    text: element.text,
                }),
                Term::Type => {
                    report.r#type.get_or_insert(element.text);
                }
                Term::Coverage => report.coverages.push(element.text),
                Term::Description => report.descriptions.push(Description {
                    lang: element.lang,
                    text: element.text,
                }),
                Term::Format => report.formats.push(element.text),
                Term::Publisher => report.publishers.push(element.text),
                Term::Relation => report.relations.push(element.text),
                Term::Rights => report.rights.push(element.text),
                Term::Subject => report.subjects.push(element.text),
            }
        }
        report.dates.extend(
            package
                .primary_expressions
                .into_iter()
                .map(|Date { event, text }| (event, text)),
        );
        report
    }
}

impl Display for Report {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(f, "package")?;
        writeln!(f, "  version: {}", self.version)?;
        writeln!(f, "  unique-identifier: {}", self.unique_identifier)?;
        for identifier in &self.identifiers {
            write!(f, "{identifier}")?;
        }
        for title in &self.titles {
            write!(f, "{title}")?;
        }
        for language in &self.languages {
            writeln!(f, "language: {language}")?;
        }
        for contributor in &self.contributors {
            write!(f, "{}", Credit("contributor", contributor))?;
        }
        for creator in &self.creators {
            write!(f, "{}", Credit("creator", creator))?;
        }
        for (event, date) in &self.dates {
            writeln!(f, "date")?;
            writeln!(f, "  event: {}", event.name())?;
            writeln!(f, "  text: {date}")?;
        }
        for source in &self.sources {
            write!(f, "{source}")?;
        }
        if let Some(r#type) = &self.r#type {
            writeln!(f, "type: {type}")?;
        }
        for coverage in &self.coverages {
            writeln!(f, "coverage: {coverage}")?;
        }
        for description in &self.descriptions {
            write!(f, "{description}")?;
        }
        for (label, values) in [
            ("format", &self.formats),
            ("publisher", &self.publishers),
            ("relation", &self.relations),
            ("rights", &self.rights),
            ("subject", &self.subjects),
        ] {
            for value in values {
                writeln!(f, "{label}: {value}")?;
            }
        }
        Ok(())
    }
}

struct Identifier {
    id: Option<ElementId>,
    identifier_type: Option<String>,
    scheme: Option<String>,
    text: String,
}

impl Display for Identifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(f, "identifier")?;
        if let Some(id) = &self.id {
            writeln!(f, "  id: {id}")?;
        }
        if let Some(identifier_type) = &self.identifier_type {
            writeln!(f, "  identifier-type: {identifier_type}")?;
        }
        if let Some(scheme) = &self.scheme {
            writeln!(f, "  scheme: {scheme}")?;
        }
        writeln!(f, "  text: {}", self.text)
    }
}

struct Title {
    lang: Option<String>,
    title_type: Option<String>,
    display_seq: Option<i64>,
    text: String,
}

impl Display for Title {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.lang.is_none() && self.title_type.is_none() && self.display_seq.is_none() {
            return writeln!(f, "title: {}", self.text);
        }
        writeln!(f, "title")?;
        writeln!(f, "  text: {}", self.text)?;
        if let Some(lang) = &self.lang {
            writeln!(f, "  lang: {lang}")?;
        }
        if let Some(title_type) = &self.title_type {
            writeln!(f, "  title-type: {title_type}")?;
        }
        if let Some(seq) = self.display_seq {
            writeln!(f, "  display-seq: {seq}")?;
        }
        Ok(())
    }
}

struct Agent {
    role: Option<String>,
    file_as: Option<String>,
    display_seq: Option<i64>,
    text: String,
}

struct Credit<'a>(&'static str, &'a Agent);

impl Display for Credit<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Credit(label, creator) = self;
        if creator.role.is_none() && creator.file_as.is_none() && creator.display_seq.is_none() {
            return writeln!(f, "{label}: {}", creator.text);
        }
        writeln!(f, "{label}")?;
        writeln!(f, "  text: {}", creator.text)?;
        if let Some(file_as) = &creator.file_as {
            writeln!(f, "  file-as: {file_as}")?;
        }
        if let Some(role) = &creator.role {
            writeln!(f, "  role: {role}")?;
        }
        if let Some(seq) = creator.display_seq {
            writeln!(f, "  display-seq: {seq}")?;
        }
        Ok(())
    }
}

struct Source {
    identifier_type: Option<String>,
    scheme: Option<String>,
    source_of: Option<String>,
    text: String,
}

impl Display for Source {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.identifier_type.is_none() && self.scheme.is_none() && self.source_of.is_none() {
            return writeln!(f, "source: {}", self.text);
        }
        writeln!(f, "source")?;
        writeln!(f, "  text: {}", self.text)?;
        if let Some(identifier_type) = &self.identifier_type {
            writeln!(f, "  identifier-type: {identifier_type}")?;
        }
        if let Some(scheme) = &self.scheme {
            writeln!(f, "  scheme: {scheme}")?;
        }
        if let Some(source_of) = &self.source_of {
            writeln!(f, "  source-of: {source_of}")?;
        }
        Ok(())
    }
}

struct Description {
    lang: Option<String>,
    text: String,
}

impl Display for Description {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match &self.lang {
            None => writeln!(f, "description: {}", self.text),
            Some(lang) => {
                writeln!(f, "description")?;
                writeln!(f, "  lang: {lang}")?;
                writeln!(f, "  text: {}", self.text)
            }
        }
    }
}
