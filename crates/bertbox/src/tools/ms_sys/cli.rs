use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Args, value_parser};

use super::apply::{Heads, Request};
use super::record::{Kind, RECORDS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Auto,
    Record(Kind),
}

#[derive(Args, Debug)]
#[command(
    about = "Write a Microsoft-compatible boot record to a device, or identify the one it has",
    after_help = "Warning: Writing the wrong kind of boot record to a device might\n\
                  destroy partition information or file system!"
)]
pub struct Invocation {
    /// Force writing of boot record
    #[arg(short, long)]
    pub force: bool,

    /// Reset partition disk label in boot record
    #[arg(short = 'l', long = "wipelabel")]
    pub wipe_label: bool,

    /// Write partition info (hidden sectors, heads and drive id) to boot
    /// record
    #[arg(short, long)]
    pub partition: bool,

    /// Manually set number of heads if partition info is written
    #[arg(short = 'H', long, value_name = "N", value_parser = value_parser!(u16).range(1..))]
    pub heads: Option<u16>,

    /// Manually set number of bytes per sector
    #[arg(
        short = 'B',
        long = "bps",
        value_name = "N",
        default_value_t = 512,
        value_parser = value_parser!(u64).range(512..=65536)
    )]
    pub bytes_per_sector: u64,

    /// Write OEM ID string to file system
    #[arg(short = 'O', long = "writeoem", value_name = "ID")]
    pub oem_id: Option<OsString>,

    /// Write Windows Disk Signature, in hexadecimal, to MBR
    #[arg(short = 'S', long = "writewds", value_name = "HEX", value_parser = disk_signature)]
    pub disk_signature: Option<u32>,

    /// Device or image file to inspect or write to
    pub device: PathBuf,

    #[command(flatten)]
    records: RecordSwitches,
}

/// A single selected boot record, parsed from the mutually exclusive legacy switches.
#[derive(Debug)]
struct RecordSwitches {
    selected: Option<Selection>,
}

impl Args for RecordSwitches {
    fn augment_args(mut command: clap::Command) -> clap::Command {
        let switches = [
            ("fat12", "Write a FAT12 floppy boot record to device"),
            (
                "fat32nt5",
                "Write a FAT32 partition NT5.0 boot record to device",
            ),
            (
                "fat32nt6",
                "Write a FAT32 partition NT6.0 boot record to device",
            ),
            (
                "exfatnt6",
                "Write a EXFAT partition NT6.0 boot record to device",
            ),
            (
                "fat32pe",
                "Write a FAT32 partition PE boot record to device",
            ),
            ("fat32", "Write a FAT32 partition DOS boot record to device"),
            (
                "fat32free",
                "Write a FAT32 partition FreeDOS boot record to device",
            ),
            (
                "fat16free",
                "Write a FAT16 partition FreeDOS boot record to device",
            ),
            ("fat16", "Write a FAT16 partition DOS boot record to device"),
            (
                "ntfs",
                "Write a NTFS partition Windows 7 boot record to device",
            ),
            (
                "fat16ros",
                "Write a FAT16 partition ReactOS boot record to device",
            ),
            (
                "fat32ros",
                "Write a FAT32 partition ReactOS boot record to device",
            ),
            (
                "fat32kos",
                "Write a FAT32 partition KolibriOS boot record to device",
            ),
            ("mbr7", "Write a Windows 7 MBR to device"),
            ("mbrvista", "Write a Windows Vista MBR to device"),
            ("mbr", "Write a Windows 2000/XP/2003 MBR to device"),
            ("mbr95b", "Write a Windows 95B/98/98SE/ME MBR to device"),
            ("mbrdos", "Write a DOS/Windows NT MBR to device"),
            ("mbrsyslinux", "Write a Syslinux MBR to device"),
            ("mbrgptsyslinux", "Write a Syslinux GPT MBR to device"),
            ("mbrreactos", "Write a ReactOS MBR to device"),
            ("mbrkolibrios", "Write a KolibriOS MBR to device"),
            ("mbrrufus", "Write a Rufus MBR to device"),
            ("mbrgrub4dos", "Write a Grub4Dos MBR to device"),
            ("mbrgrub2", "Write a Grub 2 MBR to device"),
            ("mbrzero", "Write an empty (zeroed) MBR to device"),
        ];
        for (name, help) in switches {
            let record = RECORDS
                .iter()
                .find(|record| record.long == name)
                .expect("known boot record");
            command = command.arg(
                clap::Arg::new(name)
                    .long(name)
                    .short(record.short)
                    .action(clap::ArgAction::SetTrue)
                    .help(help)
                    .help_heading("Boot records")
                    .group("RecordSwitches"),
            );
        }
        command
            .arg(
                clap::Arg::new("write")
                    .long("write")
                    .short('w')
                    .action(clap::ArgAction::SetTrue)
                    .help("Write automatically selected boot record to device")
                    .help_heading("Boot records")
                    .group("RecordSwitches"),
            )
            .group(clap::ArgGroup::new("RecordSwitches").multiple(false))
    }

    fn augment_args_for_update(command: clap::Command) -> clap::Command {
        Self::augment_args(command)
    }
}

impl clap::FromArgMatches for RecordSwitches {
    fn from_arg_matches(matches: &clap::ArgMatches) -> Result<Self, clap::Error> {
        let selected = if matches.get_flag("write") {
            Some(Selection::Auto)
        } else {
            RECORDS
                .iter()
                .find(|record| matches.get_flag(record.long))
                .map(|record| Selection::Record(record.kind))
        };
        Ok(Self { selected })
    }

    fn update_from_arg_matches(&mut self, matches: &clap::ArgMatches) -> Result<(), clap::Error> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

impl Invocation {
    pub const fn selection(&self) -> Option<Selection> {
        self.records.selected
    }

    pub const fn writes(&self) -> bool {
        self.selection().is_some()
            || self.partition
            || self.oem_id.is_some()
            || self.disk_signature.is_some()
    }

    pub fn request(&self, record: Option<Kind>) -> Request {
        Request {
            record,
            force: self.force,
            wipe_label: self.wipe_label,
            partition: self
                .partition
                .then_some(self.heads.map_or(Heads::Kernel, Heads::Given)),
            bytes_per_sector: self.bytes_per_sector,
            oem_id: self
                .oem_id
                .as_ref()
                .map(|id| id.as_encoded_bytes().to_vec()),
            disk_signature: self.disk_signature,
        }
    }
}

fn disk_signature(text: &str) -> Result<u32, String> {
    let digits = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("not a hexadecimal number".to_owned());
    }
    u32::from_str_radix(digits, 16).map_err(|_| "does not fit in 32 bits".to_owned())
}
