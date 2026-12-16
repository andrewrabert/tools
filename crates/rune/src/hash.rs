//! Digests, in lowercase hexadecimal.

use std::fs::File;
use std::io::{BufReader, Read};

use rune::{ContextError, Module};
use sha2::{Digest, Sha256};

use crate::contents::Contents;
use crate::error::Error;

const CHUNK: usize = 64 * 1024;

#[rune::function]
fn sha256(contents: Contents) -> String {
    hex::encode(Sha256::digest(contents.0))
}

#[rune::function]
fn sha256_file(path: &str) -> Result<String, Error> {
    let mut file = BufReader::new(File::open(path).map_err(Error::path("reading", path))?);
    let mut digest = Sha256::new();
    let mut chunk = vec![0; CHUNK];
    loop {
        let length = file
            .read(&mut chunk)
            .map_err(Error::path("reading", path))?;
        if length == 0 {
            return Ok(hex::encode(digest.finalize()));
        }
        digest.update(&chunk[..length]);
    }
}

/// Digests of text, bytes and files.
#[rune::module(::hash)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.function_meta(sha256)?;
    module.function_meta(sha256_file)?;
    Ok(module)
}
