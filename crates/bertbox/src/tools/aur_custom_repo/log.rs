//! Progress messages on stderr, prefixed with their level.
use std::sync::atomic::{AtomicBool, Ordering};

static VERBOSE: AtomicBool = AtomicBool::new(false);

pub fn set_verbose(verbose: bool) {
    VERBOSE.store(verbose, Ordering::Relaxed);
}

pub fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

macro_rules! debug {
    ($($arg:tt)*) => {
        if $crate::tools::aur_custom_repo::log::verbose() {
            eprintln!("DEBUG: {}", format_args!($($arg)*));
        }
    };
}

macro_rules! info {
    ($($arg:tt)*) => { eprintln!("INFO: {}", format_args!($($arg)*)) };
}

macro_rules! warning {
    ($($arg:tt)*) => { eprintln!("WARNING: {}", format_args!($($arg)*)) };
}

macro_rules! error {
    ($($arg:tt)*) => { eprintln!("ERROR: {}", format_args!($($arg)*)) };
}

pub(crate) use {debug, error, info, warning};
