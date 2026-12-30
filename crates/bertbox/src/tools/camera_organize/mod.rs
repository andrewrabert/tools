mod camera_file;
mod capture_date;
mod cli;
mod library;

use std::collections::BTreeSet;
use std::fs;
use std::process::{Command, ExitCode};

use anyhow::{Context, Result, bail};
use indicatif::ProgressBar;

use crate::pool;
use crate::tools::Tool;
use crate::tools::camera_organize::camera_file::CameraFile;
use crate::tools::camera_organize::capture_date::Dating;
pub use crate::tools::camera_organize::cli::CameraOrganize;
use crate::tools::camera_organize::library::Library;
use crate::walk;

impl Tool for CameraOrganize {
    const ABOUT: &'static str = "Move photos and videos into a library by the day they were taken";

    fn run(self) -> Result<ExitCode> {
        run(self)
    }
}

fn run(args: CameraOrganize) -> Result<ExitCode> {
    let mut files = BTreeSet::new();
    for path in &args.paths {
        for entry in walk::entries(path) {
            let entry = entry?;
            if entry.file_type().is_file() {
                files.insert(entry.into_path());
            }
        }
    }

    let mut media = Vec::new();
    for path in files {
        match CameraFile::of(&path) {
            CameraFile::Medium(medium) => media.push((path, medium)),
            CameraFile::Catalog if args.copy => {}
            CameraFile::Catalog if args.dry_run => println!("delete {}", path.display()),
            CameraFile::Catalog => {
                fs::remove_file(&path).with_context(|| format!("deleting {}", path.display()))?;
            }
            CameraFile::Script => {}
            CameraFile::Unknown => {
                eprintln!("warning: unhandled extension: {}", path.display());
            }
        }
    }

    let library = Library::new(args.target);
    let progress = ProgressBar::new(media.len() as u64);
    let mut code = ExitCode::SUCCESS;
    // Files are dated side by side but filed one at a time, so no two are given the same place.
    pool::run(
        media,
        pool::jobs(0)?,
        |(path, _)| Dating::of(path),
        |(path, medium), dating| -> Result<()> {
            for failure in &dating.failures {
                progress.suspend(|| eprintln!("warning: {}: {failure:#}", path.display()));
            }
            let outcome = library
                .place_for(&path, medium, dating.captured)
                .and_then(|place| {
                    if args.dry_run {
                        let verb = if args.copy { "copy" } else { "move" };
                        progress.suspend(|| {
                            println!("{verb} {} -> {}", path.display(), place.display());
                        });
                        Ok(())
                    } else if args.copy {
                        library::copy(&path, &place)
                    } else {
                        library::relocate(&path, &place)
                    }
                });
            if let Err(error) = outcome {
                progress.suspend(|| eprintln!("error: {error:#}"));
                code = ExitCode::FAILURE;
            }
            progress.inc(1);
            Ok(())
        },
    )?;
    progress.finish();

    if !args.dry_run {
        let status = Command::new("immich-sol")
            .arg("scan")
            .status()
            .context("running immich-sol")?;
        if !status.success() {
            bail!("immich-sol scan failed: {status}");
        }
    }
    Ok(code)
}
