pub mod archive;
pub mod audio_tag;
pub mod aur_custom_repo;
pub mod b64;
pub mod base16_shell_preview;
pub mod bertbox;
pub mod broken_links;
pub mod bwrapped;
pub mod cb;
pub mod cdemu_tool;
pub mod claude_config;
pub mod claude_statusline;
pub mod code_nuke;
#[cfg(target_os = "linux")]
pub mod cpustress;
pub mod cue_tool;
pub mod dl;
pub mod empty_tree;
pub mod encode_utf8;
pub mod epubmeta;
#[cfg(target_os = "linux")]
pub mod evhz;
pub mod exit_code;
pub mod external;
pub mod fanpipe;
pub mod fat32_bootsector;
pub mod fat32_format_for_windows98;
pub mod ffmpeg_concat;
pub mod ffmpeg_cropdetect;
pub mod ffmpeg_extract_slice;
pub mod ffmpeg_remove_duplicate_frames;
pub mod file_hash_recorder;
pub mod find_dupes;
pub mod find_file_exts;
pub mod fix_path;
pub mod forgejo;
pub mod geoip;
pub mod git;
pub mod hexd;
pub mod img;
pub mod img_size;
pub mod img_to_interpolated_video;
pub mod immich_remote;
pub mod jdownloader_remote;
pub mod json;
pub mod lmk;
pub mod lnkedit;
pub mod lust;
pub mod mac_address;
pub mod mime;
pub mod mime_ext;
pub mod minijinja;
pub mod mkv_convert;
pub mod mkv_extract_languages;
pub mod mkv_find_lang;
pub mod mkv_info_recorder;
pub mod mkv_language_strip;
pub mod mkv_preview;
pub mod mkv_set_title_from_filename;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod ms_sys;
pub mod multihash;
pub mod music_organizer;
pub mod network_scan;
pub mod ntfs_fix_boot_sector;
pub mod open;
pub mod path_renamer;
pub mod pathbin;
pub mod pathcacher;
pub mod pending_sync;
pub mod pi_config;
pub mod powerz_logger;
pub mod preview;
pub mod proton;
pub mod publicip;
pub mod qr;
pub mod radix;
pub mod redump_verifier;
pub mod reencode_lossless;
pub mod rerename;
pub mod rhaix;
pub mod rife;
pub mod surface_spec;
pub mod syncthing_conflicts;
pub mod syncthing_stversions;
pub mod three_ds_rom_tool;
pub mod tmux;
pub mod txt;
pub mod ud;
pub mod url;
pub mod urlextract;
pub mod zip_recompress;
pub mod zlib;

use std::process::ExitCode;

use clap::Args;

pub trait Tool: Args {
    /// The one-line description of the tool, in its help and in bertbox's list of tools.
    const ABOUT: &'static str;

    fn run(self) -> ExitCode;

    /// Runs the tool, or returns a usage error it found after parsing, which bertbox reports
    /// with the command it parsed.
    fn try_run(self) -> Result<ExitCode, clap::Error> {
        Ok(self.run())
    }
}
