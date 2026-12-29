use std::env;
use std::ffi::OsString;
use std::io::{self, Write};

use clap::{Command, ValueEnum};
use clap_complete::{
    Generator,
    env::EnvCompleter,
    shells::{Fish, Zsh},
};

#[derive(Clone, Copy, ValueEnum)]
pub enum Shell {
    Fish,
    Zsh,
}

impl Shell {
    /// The environment variable through which a shell asks a command what could come next.
    pub const ASKING: &'static str = "COMPLETE";

    pub fn try_generate(self, command: &Command, output: &mut dyn Write) -> io::Result<()> {
        match self {
            Self::Fish => Fish.try_generate(command, output),
            Self::Zsh => Zsh.try_generate(command, output),
        }
    }

    /// Writes what makes the shell ask the command itself, by its name, what could come next on
    /// its command line.
    pub fn try_register(self, command: &Command, output: &mut dyn Write) -> io::Result<()> {
        let name = command.get_name();
        self.asked()
            .write_registration(Self::ASKING, name, name, name, output)
    }

    /// Writes what could come next after `words`, the command line so far, as the shell reads it.
    pub fn try_complete(
        self,
        command: &mut Command,
        words: Vec<OsString>,
        output: &mut dyn Write,
    ) -> io::Result<()> {
        self.asked()
            .write_complete(command, words, env::current_dir().ok().as_deref(), output)
    }

    fn asked(self) -> &'static dyn EnvCompleter {
        match self {
            Self::Fish => &clap_complete::env::Fish,
            Self::Zsh => &clap_complete::env::Zsh,
        }
    }
}
