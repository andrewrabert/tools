use std::io::{self, Write};

use clap::{Command, ValueEnum};
use clap_complete::{
    Generator,
    shells::{Fish, Zsh},
};

#[derive(Clone, Copy, ValueEnum)]
pub enum Shell {
    Fish,
    Zsh,
}

impl Shell {
    pub fn try_generate(self, command: &Command, output: &mut dyn Write) -> io::Result<()> {
        match self {
            Self::Fish => Fish.try_generate(command, output),
            Self::Zsh => Zsh.try_generate(command, output),
        }
    }
}
