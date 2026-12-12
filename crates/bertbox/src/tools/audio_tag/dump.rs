use std::path::{self, Path, PathBuf};
use std::slice;

use anyhow::{Context, Result, bail};

use crate::tools::audio_tag::audio_file::AudioFile;
use crate::tools::audio_tag::document::{Document, Layout};

/// Write tags as JSON, to a file or else to stdout.
pub enum Dump {
    /// The tags of one file, as a flat document.
    File {
        file: AudioFile,
        output: Option<PathBuf>,
    },
    /// The tags of every audio file under a directory.
    Dir {
        dir: PathBuf,
        layout: Layout,
        output: Option<PathBuf>,
    },
}

impl Dump {
    /// The dump of the file or directory at `path`. Only a directory has a structured
    /// layout.
    pub fn new(path: &Path, layout: Layout, output: Option<PathBuf>) -> Result<Self> {
        let path = path::absolute(path).with_context(|| format!("resolving {}", path.display()))?;
        if path.is_dir() {
            Ok(Self::Dir {
                dir: path,
                layout,
                output,
            })
        } else if path.is_file() {
            if matches!(layout, Layout::Structured) {
                bail!("structured mode requires a directory");
            }
            Ok(Self::File {
                file: AudioFile::at(path),
                output,
            })
        } else if !path.exists() {
            bail!("path does not exist: {}", path.display());
        } else {
            bail!("invalid path: {}", path.display());
        }
    }

    pub fn run(&self) -> Result<()> {
        let (document, dumped, output) = match self {
            Self::File { file, output } => {
                let document = Document::of(slice::from_ref(file), Layout::Flat)?;
                let dumped = format!("Dumped tags from {}", file.path().display());
                (document, dumped, output)
            }
            Self::Dir {
                dir,
                layout,
                output,
            } => {
                let document = Document::of(&AudioFile::under(dir)?, *layout)?;
                let dumped = match &document {
                    Document::Flat(files) => format!("\nDumped {} files", files.len()),
                    Document::Structured(albums) => {
                        format!("\nDumped {} directories", albums.len())
                    }
                };
                (document, dumped, output)
            }
        };
        document.write(output.as_deref())?;
        if let Some(output) = output {
            eprintln!("{dumped} to {}", output.display());
        }
        Ok(())
    }
}
