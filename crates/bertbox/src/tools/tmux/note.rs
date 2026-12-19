use std::env;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use anyhow::{Context, Result, bail};
use clap::Args as ClapArgs;

use crate::paths::RelativePath;
use crate::tmux;
use crate::tools::Tool;
use crate::tools::tmux::exit_code;

const NOTE_FILE: &str = "NOTES.md";

#[derive(ClapArgs)]
#[command(
    about = <Self as Tool>::ABOUT
)]
pub struct Note {
    #[arg(
        long,
        env = "TMUX_NOTES_DIR",
        value_name = "DIR",
        help = "notes directory"
    )]
    pub dir: PathBuf,
    #[arg(
        long,
        help = "open the client's active pane's notes in nvim, for running in a popup"
    )]
    pub popup: bool,
}

impl Tool for Note {
    const ABOUT: &'static str = "Print the path of this tmux pane's notes, <tab>/<pane>/NOTES.md, or open the active pane's in nvim";

    fn run(self) -> ExitCode {
        let popup = self.popup;
        let result = run(&self);
        if popup && let Err(error) = &result {
            // A popup's stderr vanishes with it; show the error in tmux too.
            let _ = tmux::run(["display-message", &format!("tmux-note: {error:#}")]);
        }
        exit_code(result)
    }
}

fn run(args: &Note) -> Result<()> {
    if tmux::current_socket()
        .map_err(anyhow::Error::msg)?
        .is_none()
    {
        bail!("not inside tmux");
    }
    let pane = if args.popup {
        // A popup has no pane of its own: without -t, tmux resolves the client's active pane,
        // which is the one under the popup. Pin its id so every later query sees the same pane.
        display(None, "#{pane_id}")?
    } else {
        // The pane this process runs in, whichever pane is active.
        env::var("TMUX_PANE")
            .ok()
            .filter(|pane| !pane.is_empty())
            .context("TMUX_PANE is not set; run in a tmux pane, or pass --popup")?
    };
    let notes = NotesDir::new(&args.dir)?;
    let note = notes.note_file(&pane_location(&pane)?)?;
    if !args.popup {
        println!("{}", note.display());
        return Ok(());
    }
    Err(Command::new("nvim")
        .current_dir(&notes.0)
        .args(["-c", "EnableAutoSave"])
        .arg(&note)
        .exec())
    .context("running nvim")
}

/// The named tab, then the pane label, each split on `/`.
fn pane_location(pane: &str) -> Result<RelativePath> {
    // @renamed is set by the window rename bindings; @pane_label by tmux-pane-title.
    let renamed = display(Some(pane), "#{@renamed}")?;
    let tab = if renamed == "on" {
        display(Some(pane), "#{window_name}")?
    } else {
        String::new()
    };
    let label = display(Some(pane), "#{@pane_label}")?;
    Ok(RelativePath::parse(&tab)?.join(&RelativePath::parse(&label)?))
}

struct NotesDir(PathBuf);

impl NotesDir {
    fn new(root: &Path) -> Result<Self> {
        fs::create_dir_all(root).with_context(|| format!("creating {}", root.display()))?;
        let root =
            fs::canonicalize(root).with_context(|| format!("resolving {}", root.display()))?;
        Ok(Self(root))
    }

    /// Creates the note's directory and returns the note's path.
    fn note_file(&self, location: &RelativePath) -> Result<PathBuf> {
        let dir = self.0.join(location);
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        // Segments cannot escape the root; this guards against symlinks inside it.
        let resolved =
            fs::canonicalize(&dir).with_context(|| format!("resolving {}", dir.display()))?;
        if !resolved.starts_with(&self.0) {
            bail!("{location} resolves outside {}", self.0.display());
        }
        Ok(dir.join(NOTE_FILE))
    }
}

/// Expands `format` for `pane`, or for the current pane when `None`.
fn display(pane: Option<&str>, format: &str) -> Result<String> {
    let mut args = vec!["display-message", "-p"];
    if let Some(pane) = pane {
        args.extend(["-t", pane]);
    }
    args.push(format);
    let output = tmux::capture(args).map_err(anyhow::Error::msg)?;
    let output = String::from_utf8(output).context("reading tmux output")?;
    Ok(output.trim_end_matches('\n').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_file_stays_under_the_root() {
        let scratch = tempfile::tempdir().unwrap();
        let notes = NotesDir::new(scratch.path()).unwrap();
        let note = notes
            .note_file(&RelativePath::parse("my-repo/#248").unwrap())
            .unwrap();
        assert_eq!(note, notes.0.join("my-repo").join("#248").join(NOTE_FILE));
        assert!(note.parent().unwrap().is_dir());
    }

    #[test]
    fn empty_location_is_the_root_note() {
        let scratch = tempfile::tempdir().unwrap();
        let notes = NotesDir::new(scratch.path()).unwrap();
        let note = notes.note_file(&RelativePath::default()).unwrap();
        assert_eq!(note, notes.0.join(NOTE_FILE));
    }

    #[test]
    fn note_file_refuses_a_symlink_out_of_the_root() {
        let scratch = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), scratch.path().join("escape")).unwrap();
        let notes = NotesDir::new(scratch.path()).unwrap();
        assert!(
            notes
                .note_file(&RelativePath::parse("escape").unwrap())
                .is_err()
        );
    }
}
