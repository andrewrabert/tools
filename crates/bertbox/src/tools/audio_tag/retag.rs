use anyhow::Result;

use crate::source::Source;
use crate::tools::audio_tag::audio_file::AudioFile;
use crate::tools::audio_tag::document::Layout;
use crate::tools::audio_tag::tags::{Changes, TagName};

/// The changes to make to one file.
pub struct Edit {
    pub file: AudioFile,
    pub changes: Changes,
}

/// Rewrite the tags of files, printing each tag that changes.
pub enum Retag {
    /// Make the same changes to each file, keeping its other tags.
    Set {
        files: Vec<AudioFile>,
        changes: Changes,
    },
    /// Make the changes a JSON document names for each file, keeping its other tags.
    Merge { input: Source, layout: Layout },
    /// Give each file exactly the tags a JSON document sets for it.
    Replace { input: Source, layout: Layout },
}

impl Retag {
    pub fn run(&self) -> Result<()> {
        let (verb, past) = match self {
            Retag::Set { .. } => ("Setting", "Set"),
            Retag::Merge { .. } => ("Merging", "Merged"),
            Retag::Replace { .. } => ("Replacing", "Replaced"),
        };
        let edits: Vec<Edit> = match self {
            Retag::Set { files, changes } => files
                .iter()
                .map(|file| Edit {
                    file: file.clone(),
                    changes: changes.clone(),
                })
                .collect(),
            Retag::Merge { input, layout } | Retag::Replace { input, layout } => {
                layout.read(input)?
            }
        };
        let mut changed = 0;
        let mut unchanged = 0;
        for Edit { file, changes } in &edits {
            if !file.path().exists() {
                eprintln!("File not found: {}", file.path().display());
                continue;
            }
            let current = file.tags()?;
            let new = match self {
                Retag::Set { .. } | Retag::Merge { .. } => changes.merged(&current),
                Retag::Replace { .. } => changes.replacement(),
            };
            if current == new {
                unchanged += 1;
                continue;
            }
            eprintln!("{verb}: {}", file.path().display());
            let mut names: Vec<&TagName> = current
                .iter()
                .chain(new.iter())
                .map(|tag| tag.name)
                .collect();
            names.sort_by_key(|name| name.as_str());
            names.dedup();
            for name in names {
                let (old, new) = (current.get(name), new.get(name));
                if old == new {
                    continue;
                }
                let old =
                    old.map_or_else(|| "None".to_owned(), |values| format!("{:?}", &values[..]));
                let new = new.map_or_else(
                    || "[deleted]".to_owned(),
                    |values| format!("{:?}", &values[..]),
                );
                eprintln!("  {}: {old} -> {new}", name.as_str().to_uppercase());
            }
            file.retag(&new)?;
            changed += 1;
        }
        eprintln!("\n{past} {changed} files, {unchanged} unchanged");
        Ok(())
    }
}
