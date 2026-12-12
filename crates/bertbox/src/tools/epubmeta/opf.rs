use std::collections::HashMap;
use std::fmt::{self, Display, Formatter};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::{Context, Result, bail};
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{NamespaceResolver, ResolveResult};
use quick_xml::{NsReader, XmlVersion};

const CONTAINER_FILE: &str = "META-INF/container.xml";
const OPF: &str = "http://www.idpf.org/2007/opf";
const DUBLIN_CORE: &str = "http://purl.org/dc/elements/1.1/";
const XML: &str = "http://www.w3.org/XML/1998/namespace";

pub struct PackageDocument {
    pub package: Package,
    pub dublin_core_elements: Vec<DublinCoreElement>,
    pub refinements: Refinements,
    pub primary_expressions: Vec<Date>,
}

pub struct Package {
    pub version: PackageVersion,
    pub unique_identifier: ElementId,
}

pub struct PackageVersion(String);

impl Display for PackageVersion {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ElementId(String);

impl Display for ElementId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The subexpressions of the `<meta>` elements, by the element each refines;
/// a `<meta>` without `refines` refines every element without an `id`.
#[derive(Default)]
pub struct Refinements(HashMap<Option<ElementId>, Subexpressions>);

impl Refinements {
    pub fn of(&self, id: Option<&ElementId>) -> Subexpressions {
        self.0.get(&id.cloned()).cloned().unwrap_or_default()
    }
}

pub struct Date {
    pub event: DateEvent,
    pub text: String,
}

pub struct DublinCoreElement {
    pub term: Term,
    pub id: Option<ElementId>,
    pub lang: Option<String>,
    pub role: Option<String>,
    pub file_as: Option<String>,
    pub scheme: Option<String>,
    pub text: String,
}

pub enum Term {
    Identifier,
    Title,
    Language,
    Contributor,
    Creator,
    Date(DateEvent),
    Source,
    Type,
    Coverage,
    Description,
    Format,
    Publisher,
    Relation,
    Rights,
    Subject,
}

#[derive(Clone, Default)]
pub struct Subexpressions {
    pub identifier_type: Option<IdentifierType>,
    pub title_type: Option<String>,
    pub display_seq: Option<i64>,
    pub role: Option<String>,
    pub file_as: Option<String>,
    pub source_of: Option<String>,
}

#[derive(Clone)]
pub struct IdentifierType {
    pub text: String,
    pub scheme: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DateEvent {
    Available,
    Created,
    Date,
    DateAccepted,
    DateCopyrighted,
    DateSubmitted,
    Publication,
    Issued,
    Modified,
    Valid,
}

impl DateEvent {
    /// The event a `dcterms:` property names.
    fn from_dcterms(property: &str) -> Option<Self> {
        Some(match property {
            "dcterms:available" => DateEvent::Available,
            "dcterms:created" => DateEvent::Created,
            "dcterms:date" => DateEvent::Date,
            "dcterms:dateAccepted" => DateEvent::DateAccepted,
            "dcterms:dateCopyrighted" => DateEvent::DateCopyrighted,
            "dcterms:dateSubmitted" => DateEvent::DateSubmitted,
            "dcterms:issued" => DateEvent::Issued,
            "dcterms:modified" => DateEvent::Modified,
            "dcterms:valid" => DateEvent::Valid,
            _ => return None,
        })
    }

    /// The event the `opf:event` attribute of a `<dc:date>` names.
    fn from_opf_event(event: Option<&str>) -> Option<Self> {
        match event {
            None => Some(DateEvent::Publication),
            Some("publication") => Some(DateEvent::Created),
            Some("original-publication") => Some(DateEvent::Issued),
            Some(event) => DateEvent::from_dcterms(event),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DateEvent::Available => "available",
            DateEvent::Created => "created",
            DateEvent::Date => "date",
            DateEvent::DateAccepted => "dateAccepted",
            DateEvent::DateCopyrighted => "dateCopyrighted",
            DateEvent::DateSubmitted => "dateSubmitted",
            DateEvent::Publication => "EPUB created",
            DateEvent::Issued => "issued",
            DateEvent::Modified => "modified",
            DateEvent::Valid => "valid",
        }
    }
}

struct Attribute {
    namespace: Option<String>,
    local_name: String,
    value: String,
}

struct Open {
    element: MetadataElement,
    attributes: Vec<Attribute>,
    text: String,
    depth: usize,
}

enum MetadataElement {
    DublinCore(String),
    Meta,
}

/// The `property` of a `<meta>` element.
enum Property {
    Date(DateEvent),
    IdentifierType,
    TitleType,
    DisplaySeq,
    Role,
    FileAs,
    SourceOf,
    Other,
}

impl From<&str> for Property {
    fn from(property: &str) -> Self {
        match property {
            "identifier-type" => Property::IdentifierType,
            "title-type" => Property::TitleType,
            "display-seq" => Property::DisplaySeq,
            "role" => Property::Role,
            "file-as" => Property::FileAs,
            "source-of" => Property::SourceOf,
            property => DateEvent::from_dcterms(property).map_or(Property::Other, Property::Date),
        }
    }
}

#[derive(Default)]
struct Reading {
    package: Option<Package>,
    dublin_core_elements: Vec<DublinCoreElement>,
    refinements: Refinements,
    primary_expressions: Vec<Date>,
    in_metadata: usize,
    open: Option<Open>,
}

impl Reading {
    fn start(&mut self, namespace: Option<&str>, local_name: &str, attributes: Vec<Attribute>) {
        if let Some(open) = &mut self.open {
            open.depth += 1;
        } else if namespace == Some(OPF) && local_name == "package" {
            self.package = Some(Package {
                version: PackageVersion(
                    attribute(&attributes, None, "version").unwrap_or_default(),
                ),
                unique_identifier: ElementId(
                    attribute(&attributes, None, "unique-identifier").unwrap_or_default(),
                ),
            });
        } else if namespace == Some(OPF) && local_name == "metadata" {
            self.in_metadata += 1;
        } else if self.in_metadata > 0 && namespace == Some(DUBLIN_CORE) {
            self.open = Some(Open {
                element: MetadataElement::DublinCore(local_name.to_owned()),
                attributes,
                text: String::new(),
                depth: 0,
            });
        } else if self.in_metadata > 0 && namespace == Some(OPF) && local_name == "meta" {
            self.open = Some(Open {
                element: MetadataElement::Meta,
                attributes,
                text: String::new(),
                depth: 0,
            });
        }
    }

    fn text(&mut self, text: &str) {
        if let Some(open) = &mut self.open
            && open.depth == 0
        {
            open.text.push_str(text);
        }
    }

    fn end(&mut self, namespace: Option<&str>, local_name: &str) -> Result<()> {
        match self.open.take() {
            Some(mut inner) if inner.depth > 0 => {
                inner.depth -= 1;
                self.open = Some(inner);
            }
            Some(Open { text, .. }) if text.is_empty() => {}
            Some(Open {
                element: MetadataElement::DublinCore(local_name),
                attributes,
                text,
                ..
            }) => {
                let term = match local_name.as_str() {
                    "identifier" => Term::Identifier,
                    "title" => Term::Title,
                    "language" => Term::Language,
                    "contributor" => Term::Contributor,
                    "creator" => Term::Creator,
                    "date" => {
                        match DateEvent::from_opf_event(
                            attribute(&attributes, Some(OPF), "event").as_deref(),
                        ) {
                            Some(event) => Term::Date(event),
                            None => return Ok(()),
                        }
                    }
                    "source" => Term::Source,
                    "type" => Term::Type,
                    "coverage" => Term::Coverage,
                    "description" => Term::Description,
                    "format" => Term::Format,
                    "publisher" => Term::Publisher,
                    "relation" => Term::Relation,
                    "rights" => Term::Rights,
                    "subject" => Term::Subject,
                    _ => return Ok(()),
                };
                self.dublin_core_elements.push(DublinCoreElement {
                    term,
                    id: attribute(&attributes, None, "id").map(ElementId),
                    lang: attribute(&attributes, Some(XML), "lang"),
                    role: attribute(&attributes, Some(OPF), "role"),
                    file_as: attribute(&attributes, Some(OPF), "file-as"),
                    scheme: attribute(&attributes, Some(OPF), "scheme"),
                    text,
                });
            }
            Some(Open {
                element: MetadataElement::Meta,
                attributes,
                text,
                ..
            }) => {
                let property = Property::from(
                    attribute(&attributes, None, "property")
                        .unwrap_or_default()
                        .as_str(),
                );
                let refines = attribute(&attributes, None, "refines")
                    .map(|refines| match refines.strip_prefix('#') {
                        Some(fragment) => fragment.to_owned(),
                        None => refines,
                    })
                    .filter(|id| !id.is_empty())
                    .map(ElementId);
                let refined = self.refinements.0.entry(refines).or_default();
                match property {
                    Property::Date(event) => {
                        self.primary_expressions.push(Date { event, text });
                    }
                    Property::IdentifierType => {
                        refined.identifier_type.get_or_insert(IdentifierType {
                            scheme: attribute(&attributes, None, "scheme").unwrap_or_default(),
                            text,
                        });
                    }
                    Property::TitleType => {
                        refined.title_type.get_or_insert(text);
                    }
                    Property::DisplaySeq if refined.display_seq.is_none() => {
                        refined.display_seq =
                            Some(text.trim().parse().with_context(|| {
                                format!("display-seq {text:?} is not a number")
                            })?);
                    }
                    Property::Role => {
                        refined.role.get_or_insert(text);
                    }
                    Property::FileAs => {
                        refined.file_as.get_or_insert(text);
                    }
                    Property::SourceOf => {
                        refined.source_of.get_or_insert(text);
                    }
                    Property::DisplaySeq | Property::Other => {}
                }
            }
            None => {
                if namespace == Some(OPF) && local_name == "metadata" {
                    self.in_metadata = self.in_metadata.saturating_sub(1);
                }
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<PackageDocument> {
        let Some(package) = self.package else {
            bail!("unable to parse epub metadata: no <package> element");
        };
        Ok(PackageDocument {
            package,
            dublin_core_elements: self.dublin_core_elements,
            refinements: self.refinements,
            primary_expressions: self.primary_expressions,
        })
    }
}

impl PackageDocument {
    pub fn read(path: &Path) -> Result<Self> {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let mut archive = zip::ZipArchive::new(BufReader::new(file))
            .with_context(|| format!("reading {} as a zip", path.display()))?;
        let mut entry = |name: &str| -> Result<String> {
            let mut bytes = Vec::new();
            archive
                .by_name(name)
                .with_context(|| format!("unable to locate file {name}"))?
                .read_to_end(&mut bytes)
                .with_context(|| format!("reading {name}"))?;
            let text = String::from_utf8_lossy(&bytes);
            let start = text.find('<').unwrap_or(0);
            Ok(text[start..].to_owned())
        };
        let root_file = Self::rootfile(&entry(CONTAINER_FILE)?)
            .with_context(|| format!("parsing {CONTAINER_FILE}"))?;
        Self::parse(&entry(&root_file)?).with_context(|| format!("parsing {root_file}"))
    }

    fn rootfile(container: &str) -> Result<String> {
        let mut reader = NsReader::from_str(container);
        let mut root_files = Vec::new();
        loop {
            match reader.read_event()? {
                Event::Start(element) | Event::Empty(element)
                    if element.name().prefix().is_none()
                        && element.name().local_name().as_ref() == "rootfile" =>
                {
                    let attributes = attributes_of(reader.resolver(), &element)?;
                    root_files.push(attribute(&attributes, None, "full-path").unwrap_or_default());
                }
                Event::Eof => break,
                _ => {}
            }
        }
        let [root_file] = <[String; 1]>::try_from(root_files).unwrap_or_default();
        if root_file.is_empty() {
            bail!("rootfile full-path missing");
        }
        Ok(root_file)
    }

    fn parse(document: &str) -> Result<Self> {
        let mut reader = NsReader::from_str(document);
        let mut reading = Reading::default();
        loop {
            let (namespace, event) = reader.read_resolved_event()?;
            let namespace = match namespace {
                ResolveResult::Bound(namespace) => Some(namespace.0.to_owned()),
                _ => None,
            };
            match event {
                Event::Start(element) => {
                    let attributes = attributes_of(reader.resolver(), &element)?;
                    reading.start(
                        namespace.as_deref(),
                        element.local_name().as_ref(),
                        attributes,
                    );
                }
                Event::Empty(element) => {
                    let attributes = attributes_of(reader.resolver(), &element)?;
                    reading.start(
                        namespace.as_deref(),
                        element.local_name().as_ref(),
                        attributes,
                    );
                    reading.end(namespace.as_deref(), element.local_name().as_ref())?;
                }
                Event::End(element) => {
                    reading.end(namespace.as_deref(), element.local_name().as_ref())?
                }
                Event::Text(text) => reading.text(&text.xml10_content()),
                Event::CData(text) => reading.text(&text.xml10_content()),
                Event::GeneralRef(reference) => match reference.resolve_char_ref()? {
                    Some(character) => reading.text(character.encode_utf8(&mut [0; 4])),
                    None => reading.text(
                        entity(&reference)
                            .with_context(|| format!("unknown entity &{};", &*reference))?,
                    ),
                },
                Event::Eof => break,
                _ => {}
            }
        }
        reading.finish()
    }
}

fn entity(name: &str) -> Option<&'static str> {
    resolve_predefined_entity(name).or(match name {
        "nbsp" => Some("\u{a0}"),
        "copy" => Some("©"),
        "reg" => Some("®"),
        _ => None,
    })
}

fn attributes_of(resolver: &NamespaceResolver, element: &BytesStart) -> Result<Vec<Attribute>> {
    element
        .attributes()
        .map(|attribute| {
            let attribute = attribute?;
            let (namespace, local_name) = resolver.resolve_attribute(attribute.key);
            Ok(Attribute {
                namespace: match namespace {
                    ResolveResult::Bound(namespace) => Some(namespace.0.to_owned()),
                    _ => None,
                },
                local_name: local_name.as_ref().to_owned(),
                value: attribute
                    .normalized_value_with(XmlVersion::Implicit1_0, 128, entity)?
                    .into_owned(),
            })
        })
        .collect()
}

fn attribute(
    attributes: &[Attribute],
    namespace: Option<&str>,
    local_name: &str,
) -> Option<String> {
    attributes
        .iter()
        .find(|attribute| {
            attribute.namespace.as_deref() == namespace && attribute.local_name == local_name
        })
        .map(|attribute| attribute.value.clone())
        .filter(|value| !value.is_empty())
}
