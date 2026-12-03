use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, bail};
use encoding_rs::Encoding;

use super::{Rename, occupied, require_exists};
use crate::{chardet, walk};

/// Encodings offered by `--list-candidates`, besides the detected one.
const CANDIDATES: &[&Encoding] = &[
    encoding_rs::WINDOWS_1252,
    encoding_rs::WINDOWS_1250,
    encoding_rs::WINDOWS_1251,
    encoding_rs::WINDOWS_1253,
    encoding_rs::WINDOWS_1254,
    encoding_rs::WINDOWS_1255,
    encoding_rs::WINDOWS_1256,
    encoding_rs::WINDOWS_1257,
    encoding_rs::WINDOWS_1258,
    encoding_rs::WINDOWS_874,
    encoding_rs::IBM866,
    encoding_rs::KOI8_R,
    encoding_rs::KOI8_U,
    encoding_rs::MACINTOSH,
    encoding_rs::ISO_8859_2,
    encoding_rs::ISO_8859_5,
    encoding_rs::ISO_8859_7,
    encoding_rs::ISO_8859_8,
    encoding_rs::SHIFT_JIS,
    encoding_rs::EUC_JP,
    encoding_rs::ISO_2022_JP,
    encoding_rs::GBK,
    encoding_rs::GB18030,
    encoding_rs::BIG5,
    encoding_rs::EUC_KR,
];

/// Renames of every path under `root`, `root` included, whose name is not UTF-8 to its detected decoding.
pub(super) fn plan(root: &Path) -> Result<Vec<Rename>> {
    let mut renames = Vec::new();
    let mut claimed = HashSet::new();
    for from in non_utf8_paths(root)? {
        let name = file_name(&from);
        let decoded = match chardet::to_utf8(name.as_bytes()) {
            Ok(decoded) => decoded,
            Err(error) => bail!("unable to decode {}: {error}", from.display()),
        };
        if decoded.contains(['/', '\0']) {
            bail!(
                "unable to decode {}: decodes to a path separator",
                from.display()
            );
        }
        let to = from.with_file_name(decoded.as_ref());
        if occupied(&to) || !claimed.insert(to.clone()) {
            bail!("\"{}\" already exists", to.display());
        }
        renames.push(Rename { from, to });
    }
    Ok(renames)
}

/// Prints each non-UTF-8 path followed by every distinct name it decodes to and the encodings that give it,
/// the detected encoding first.
pub(super) fn list_candidates(roots: &[PathBuf]) -> Result<ExitCode> {
    let mut found = false;
    for root in roots {
        require_exists(root)?;
        for path in non_utf8_paths(root)? {
            found = true;
            println!("{}", path.display());
            for (decoded, encodings) in candidates(file_name(&path).as_bytes()) {
                println!("  {decoded}\t{}", encodings.join(", "));
            }
            println!();
        }
    }
    Ok(if found {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// Each distinct decoding of `name` with the encodings that produce it, in order of first appearance.
fn candidates(name: &[u8]) -> Vec<(String, Vec<&'static str>)> {
    let detected = chardet::guess(name);
    let mut found: Vec<(String, Vec<&'static str>)> = Vec::new();
    for encoding in std::iter::once(detected).chain(CANDIDATES.iter().copied()) {
        if encoding == detected && !found.is_empty() {
            continue;
        }
        let Some(decoded) = encoding.decode_without_bom_handling_and_without_replacement(name)
        else {
            continue;
        };
        if decoded.contains(['/', '\0']) || decoded.chars().any(char::is_control) {
            continue;
        }
        match found.iter_mut().find(|(text, _)| *text == decoded) {
            Some((_, encodings)) => encodings.push(encoding.name()),
            None => found.push((decoded.into_owned(), vec![encoding.name()])),
        }
    }
    found
}

/// Paths under `root` whose own name is not UTF-8, deepest first so renaming one never moves another.
fn non_utf8_paths(root: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in walk::entries(root) {
        let entry = entry?;
        if entry.file_name().to_str().is_none() {
            paths.push(entry.into_path());
        }
    }
    paths.sort_by(|a, b| {
        b.components()
            .count()
            .cmp(&a.components().count())
            .then_with(|| a.cmp(b))
    });
    Ok(paths)
}

fn file_name(path: &Path) -> &OsStr {
    path.file_name().unwrap_or(path.as_os_str())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn renames_latin1_name_and_its_children_first() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join(OsStr::from_bytes(b"caf\xe9"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(OsStr::from_bytes(b"caf\xe9.txt")), "").unwrap();

        let renames = plan(temp.path()).unwrap();
        let names: Vec<_> = renames
            .iter()
            .map(|rename| rename.to.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["café.txt", "café"]);
    }

    #[test]
    fn lists_detected_encoding_first() {
        let candidates = candidates(b"caf\xe9");
        assert_eq!(candidates[0].0, "café");
        assert!(candidates[0].1.contains(&"windows-1252"));
    }
}
