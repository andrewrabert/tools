mod atomic_write;
use bertbox_core::chardet;
mod clipboard;
use bertbox_core::cue;
mod dirs;
mod dispatch;
mod env_file;
mod ffmpeg;
mod git;
mod input;
mod install_target;
mod mime;
mod mkvmerge;
mod paths;
mod picker;
use bertbox_core::pool;
mod source;
mod sqlite;
mod tmux;
mod tools;
mod urls;
mod walk;
mod wayland;
mod which;
mod yaml;
mod zip_recompress;

use std::env;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::builder::Styles;
use clap::{ArgMatches, Command, CommandFactory, FromArgMatches, Parser, Subcommand};

use crate::tools::Tool;

pub const APP_NAME: &str = env!("CARGO_CRATE_NAME");
pub const APP_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), env!("VERSION_SUFFIX"));

struct Group {
    heading: &'static str,
    description: Option<&'static str>,
    names: &'static [&'static str],
}

macro_rules! tool_groups {
    (@description) => { None };
    (@description $description:literal) => { Some($description) };
    ($tools:ident, $aliases:path; $($group:literal $(: $description:literal)? {
        $($(#[$attr:meta])* $name:literal => $module:ident :: $tool:ident),* $(,)?
    })*) => {
        #[derive(Subcommand)]
        #[command(display_name = APP_NAME)]
        enum $tools {
            $($(
                $(#[$attr])*
                #[command(name = $name, aliases = $aliases($name))]
                $tool(tools::$module::$tool),
            )*)*
        }

        impl $tools {
            const GROUPS: &[Group] = &[
                $(Group {
                    heading: $group,
                    description: tool_groups!(@description $($description)?),
                    names: &[$($(#[$attr])* $name),*],
                }),*
            ];

            fn run(self) -> ExitCode {
                match self {
                    $($($(#[$attr])* $tools::$tool(tool) => tool.run(),)*)*
                }
            }

            /// The tool answering to `name`, its own or an alias, built without the others.
            fn alone(name: &str) -> Option<Alone> {
                $($(
                    $(#[$attr])*
                    if name == $name || $aliases($name).iter().any(|alias| alias == name) {
                        return Some(Alone::of::<tools::$module::$tool>($name, $aliases($name)));
                    }
                )*)*
                None
            }
        }
    };
}

/// Parses a tool's matches and runs it.
type RunMatches = fn(&mut ArgMatches) -> Result<ExitCode, clap::Error>;

/// A single tool's command, and the function that runs the tool from that command's matches.
struct Alone {
    name: &'static str,
    command: Command,
    run: RunMatches,
}

impl Alone {
    fn of<T: Tool>(name: &'static str, aliases: Vec<String>) -> Self {
        Self {
            name,
            command: T::augment_args(Command::new(name)).aliases(aliases),
            run: |matches| T::from_arg_matches_mut(matches).map(Tool::run),
        }
    }
}

fn standalone_aliases(name: &str) -> Vec<String> {
    vec![format!("{APP_NAME}-{name}")]
}

const fn no_aliases(_name: &str) -> Vec<String> {
    Vec::new()
}

// Tools that also run under their own name.
tool_groups! {
    Tools, standalone_aliases;
    "Archive": "Create and unpack archives" {
        "archive" => archive::Archive,
        "extract" => archive::Extract,
        "zip-recompress" => zip_recompress::ZipRecompress,
    }
    "Claude" {
        "claude-config" => claude_config::ClaudeConfig,
        "claude-statusline" => claude_statusline::ClaudeStatusline,
    }
    "Clipboard" {
        "cbcopy" => cb::Cbcopy,
        "cbpaste" => cb::Cbpaste,
    }
    "Encoding" {
        "b64d" => b64::B64d,
        "b64e" => b64::B64e,
        "binary2hex" => radix::Binary2hex,
        "encode-utf8" => encode_utf8::EncodeUtf8,
        "hex2binary" => radix::Hex2binary,
        "hexd" => hexd::Hexd,
        "qr" => qr::Qr,
        "urldecode" => url::Urldecode,
        "urlencode" => url::Urlencode,
        "zlib" => zlib::Zlib,
    }
    "Files" {
        "3ds-rom-tool" => three_ds_rom_tool::ThreeDsRomTool,
        "broken-links" => broken_links::BrokenLinks,
        "code-nuke" => code_nuke::CodeNuke,
        "empty-tree" => empty_tree::EmptyTree,
        "epub-metadata" => epubmeta::EpubMetadata,
        "file-hash-recorder" => file_hash_recorder::FileHashRecorder,
        "find-dupes" => find_dupes::FindDupes,
        "find-file-exts" => find_file_exts::FindFileExts,
        "fix-path" => fix_path::FixPath,
        "mime" => mime::Mime,
        "mime-ext" => mime_ext::MimeExt,
        "mkv-preview" => mkv_preview::MkvPreview,
        "multihash" => multihash::Multihash,
        "path-renamer" => path_renamer::PathRenamer,
        "pathbin" => pathbin::Pathbin,
        "pathcacher" => pathcacher::Pathcacher,
        "preview" => preview::Preview,
        "rerename" => rerename::Rerename,
        "surface-spec" => surface_spec::SurfaceSpec,
        "syncthing-conflicts" => syncthing_conflicts::SyncthingConflicts,
        "syncthing-stversions" => syncthing_stversions::SyncthingStversions,
    }
    "Games" {
        "lnkedit" => lnkedit::Lnkedit,
        "proton" => proton::Proton,
        "redump-verifier" => redump_verifier::RedumpVerifier,
    }
    "Git" {
        "git-auto-update" => git::AutoUpdate,
        "git-check-tag-is-pushed" => git::CheckTagIsPushed,
        "git-find-repos" => git::FindRepos,
        "git-remote-tags" => git::RemoteTags,
        "git-retime" => git::Retime,
        "git-s" => git::S,
        "git-sync" => git::Sync,
        "git-tag-timestamp" => git::TagTimestamp,
        "git-undelete" => git::Undelete,
        "git-web" => git::Web,
    }
    "JSON" {
        "json-flat" => json::JsonFlat,
        "json-nest" => json::JsonNest,
        "json-re" => json::JsonRe,
    }
    "Just" {
        "lust" => lust::Lust,
        "lust-manage" => lust::LustManage,
    }
    "Media" {
        "audio-tag" => audio_tag::AudioTag,
        "cue-tool" => cue_tool::CueTool,
        "ffmpeg-concat" => ffmpeg_concat::FfmpegConcat,
        "ffmpeg-cropdetect" => ffmpeg_cropdetect::FfmpegCropdetect,
        "ffmpeg-extract-slice" => ffmpeg_extract_slice::FfmpegExtractSlice,
        "ffmpeg-remove-duplicate-frames" => ffmpeg_remove_duplicate_frames::FfmpegRemoveDuplicateFrames,
        "img-compare" => img::Compare,
        "img-convert" => img::Convert,
        "img-fixcolorspace" => img::Fixcolorspace,
        "img-metadata" => img::Metadata,
        "img-optim" => img::Optim,
        "img-size" => img_size::ImgSize,
        "img-to-interpolated-video" => img_to_interpolated_video::ImgToInterpolatedVideo,
        "mkv-convert" => mkv_convert::MkvConvert,
        "mkv-extract-languages" => mkv_extract_languages::MkvExtractLanguages,
        "mkv-find-lang" => mkv_find_lang::MkvFindLang,
        "mkv-info-recorder" => mkv_info_recorder::MkvInfoRecorder,
        "mkv-language-strip" => mkv_language_strip::MkvLanguageStrip,
        "mkv-set-title-from-filename" => mkv_set_title_from_filename::MkvSetTitleFromFilename,
        "music-organizer" => music_organizer::MusicOrganizer,
        "reencode-lossless" => reencode_lossless::ReencodeLossless,
        "rife" => rife::Rife,
    }
    "Network" {
        "dl" => dl::Dl,
        "forgejo" => forgejo::Forgejo,
        "geoip" => geoip::Geoip,
        "immich-remote" => immich_remote::ImmichRemote,
        "jdownloader-remote" => jdownloader_remote::JdownloaderRemote,
        "mac-address" => mac_address::MacAddress,
        "network-scan" => network_scan::NetworkScan,
        "publicipv4" => publicip::PublicIpv4,
        "publicipv6" => publicip::PublicIpv6,
    }
    "Pi" {
        "pi-config" => pi_config::PiConfig,
    }
    "Python" {
        "monty" => monty::Monty,
        "montyx" => montyx::Montyx,
    }
    "Rhai" {
        "rhaix" => rhaix::Rhaix,
    }
    "Rune" {
        "runex" => runex::Runex,
    }
    "System" {
        "aur-custom-repo" => aur_custom_repo::AurCustomRepo,
        "base16-shell-preview" => base16_shell_preview::Base16ShellPreview,
        "bwrapped" => bwrapped::Bwrapped,
        "cdemu-tool" => cdemu_tool::CdemuTool,
        #[cfg(target_os = "linux")]
        "cpustress" => cpustress::Cpustress,
        #[cfg(target_os = "linux")]
        "evhz" => evhz::Evhz,
        "exit-code" => exit_code::ExitCodeTool,
        "fanpipe" => fanpipe::Fanpipe,
        "fat32-bootsector" => fat32_bootsector::Fat32Bootsector,
        "fat32-format-for-windows98" => fat32_format_for_windows98::Fat32FormatForWindows98,
        "lmk" => lmk::Lmk,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        "ms-sys" => ms_sys::MsSys,
        "ntfs-fix-boot-sector" => ntfs_fix_boot_sector::NtfsFixBootSector,
        "open" => open::Open,
        "pending-sync" => pending_sync::PendingSync,
        "powerz-logger" => powerz_logger::PowerzLogger,
        "ud" => ud::Ud,
    }
    "Tmux" {
        "tmux-attach" => tmux::Attach,
        "tmux-attach-ssh" => tmux::AttachSsh,
        "tmux-chooser" => tmux::Chooser,
        "tmux-note" => tmux::Note,
        "tmux-pane-title" => tmux::PaneTitle,
        "tmux-ssh" => tmux::Ssh,
    }
    "Text" {
        "minijinja" => minijinja::Minijinja,
        "txt-alternating" => txt::Alternating,
        "txt-line-end" => txt::LineEnd,
        "txt-lower" => txt::Lower,
        "txt-trim" => txt::Trim,
        "txt-trimlines" => txt::Trimlines,
        "txt-upper" => txt::Upper,
        "txt-upper-first" => txt::UpperFirst,
        "urlextract" => urlextract::Urlextract,
    }
    "External": "Commands from upstream crates" {
        "dotenvy" => external::Dotenvy,
        "qrencode" => external::Qrencode,
        "rune" => external::Rune,
    }
}

// Tools that only run through the binary itself, never under their own name.
tool_groups! {
    InternalTools, no_aliases;
    "Bertbox": "Set up and inspect bertbox itself" {
        "completions" => bertbox::Completions,
        "install" => bertbox::Install,
        "link" => bertbox::Link,
        "list" => bertbox::List,
        "tools" => bertbox::ToolList,
        "uninstall" => bertbox::Uninstall,
        "update" => bertbox::Update,
    }
}

#[derive(Subcommand)]
enum AnyTool {
    #[command(flatten)]
    Tool(Tools),
    #[command(flatten)]
    Internal(InternalTools),
}

impl AnyTool {
    fn groups() -> impl Iterator<Item = &'static Group> {
        Tools::GROUPS.iter().chain(InternalTools::GROUPS)
    }

    fn run(self) -> ExitCode {
        match self {
            Self::Tool(tool) => tool.run(),
            Self::Internal(tool) => tool.run(),
        }
    }

    fn alone(name: &str) -> Option<Alone> {
        Tools::alone(name).or_else(|| InternalTools::alone(name))
    }
}

/// Lists the tools of `bertbox`, the command holding them all, by group.
fn with_help_template(bertbox: Command) -> Command {
    let template = help_template(&bertbox);
    bertbox.help_template(template)
}

fn help_template(tools: &Command) -> String {
    let styles = Styles::default();
    let header = styles.get_header();
    let literal = styles.get_literal();
    let width = AnyTool::groups()
        .flat_map(|group| group.names)
        .map(|name| name.len())
        .max()
        .unwrap_or(0);

    let mut template = String::from("{usage-heading} {usage}\n\n");
    for group in AnyTool::groups() {
        writeln!(template, "{header}{}:{header:#}", group.heading).expect("writing to a string");
        if let Some(description) = group.description {
            write!(template, "  {description}\n\n").expect("writing to a string");
        }
        for name in group.names {
            let about = tools
                .find_subcommand(name)
                .and_then(Command::get_about)
                .map_or_default(ToString::to_string);
            writeln!(template, "  {literal}{name:width$}{literal:#}  {about}")
                .expect("writing to a string");
        }
        template.push('\n');
    }
    write!(template, "{header}Options:{header:#}\n{{options}}").expect("writing to a string");
    template
}

#[derive(Parser)]
#[command(
    multicall = true,
    name = APP_NAME,
    version = APP_VERSION,
    propagate_version = true,
    disable_help_subcommand = true
)]
enum Cli {
    #[command(
        name = APP_NAME,
        version = APP_VERSION,
        disable_help_subcommand = true,
        subcommand_value_name = "TOOL"
    )]
    Bertbox(Bertbox),
    #[command(flatten)]
    Tool(Tools),
}

impl Cli {
    fn command_with_flags() -> Command {
        Self::command()
            // mut_subcommand would move `bertbox` last.
            .mut_subcommands(|command| {
                if command.get_name() == APP_NAME {
                    with_help_template(command)
                } else {
                    command
                }
            })
            .mut_subcommands(env_file::with_flag)
    }
}

#[derive(Parser)]
#[command(
    name = APP_NAME,
    version = APP_VERSION,
    propagate_version = true,
    disable_help_subcommand = true,
    subcommand_value_name = "TOOL"
)]
struct Bertbox {
    #[command(subcommand)]
    tool: AnyTool,
}

/// # Errors
/// Returns an error if the dispatch environment variable has an unexpected value.
pub fn take_as_bertbox() -> Result<bool> {
    let Some(value) = env::var_os(dispatch::ENV_NAME) else {
        return Ok(false);
    };
    // SAFETY: called first thing in main, before any other thread exists.
    unsafe { env::remove_var(dispatch::ENV_NAME) };
    if value != dispatch::ENV_VALUE {
        bail!(
            "{} must be {:?}, got {}",
            dispatch::ENV_NAME,
            dispatch::ENV_VALUE,
            value.display()
        );
    }
    Ok(true)
}

fn main() -> ExitCode {
    let as_bertbox = match take_as_bertbox() {
        Ok(as_bertbox) => as_bertbox,
        Err(error) => {
            eprintln!("Error: {error:?}");
            return ExitCode::FAILURE;
        }
    };
    let args: Vec<OsString> = env::args_os().collect();
    if !as_bertbox {
        tools::external::Rune::become_started(&args);
    }
    Invocation::of(as_bertbox, &args).map_or_else(
        || run_any(as_bertbox, &args),
        |invocation| invocation.run(&args),
    )
}

/// Logging for the libraries a tool uses, set up only once a tool is about to run.
fn init_logging() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
}

/// Loads the `--env-file` files named in `args`, if any, before the command is built for good.
fn load_env_files(args: &[OsString], build: impl Fn() -> Command) -> Result<()> {
    if env_file::mentioned(args) {
        env_file::load(&build())?;
    }
    Ok(())
}

/// Runs with the command of every tool, for invocations that name none or name one unknown.
fn run_any(as_bertbox: bool, args: &[OsString]) -> ExitCode {
    let build = || {
        if as_bertbox {
            env_file::with_flag(with_help_template(Bertbox::command()))
        } else {
            Cli::command_with_flags()
        }
    };
    if let Err(error) = load_env_files(args, build) {
        eprintln!("Error: {error:?}");
        return ExitCode::FAILURE;
    }
    // clap snapshots `Arg::env` values when the command is built.
    let command = build();
    let tool = if as_bertbox {
        parse::<Bertbox>(command, args).tool
    } else {
        match parse::<Cli>(command, args) {
            Cli::Bertbox(Bertbox { tool }) => tool,
            Cli::Tool(tool) => AnyTool::Tool(tool),
        }
    };
    init_logging();
    tool.run()
}

/// How the binary was invoked when it names a known tool, which is then the only one built.
enum Invocation {
    /// Under the tool's own name, or `bertbox-<tool>`.
    Standalone(&'static str),
    /// As `bertbox <tool>`.
    Bertbox(&'static str),
    /// As `bertbox <tool>` with `BERTBOX_AS_BERTBOX` set.
    AsBertbox(&'static str),
}

impl Invocation {
    fn of(as_bertbox: bool, args: &[OsString]) -> Option<Self> {
        let tool_name = || AnyTool::alone(args.get(1)?.to_str()?).map(|alone| alone.name);
        if as_bertbox {
            return tool_name().map(Invocation::AsBertbox);
        }
        let program = Path::new(args.first()?).file_name()?.to_str()?;
        if program == APP_NAME {
            return tool_name().map(Invocation::Bertbox);
        }
        Tools::alone(program).map(|alone| Self::Standalone(alone.name))
    }

    /// The command and runner of the tool this invocation names.
    fn tool(&self) -> Alone {
        let name = match self {
            Self::Standalone(name) | Self::Bertbox(name) | Self::AsBertbox(name) => name,
        };
        AnyTool::alone(name).expect("an invocation names a known tool")
    }

    fn build(&self) -> (Command, RunMatches) {
        let Alone {
            command: tool, run, ..
        } = self.tool();
        let command = match self {
            Self::Standalone(_) => multicall_root()
                .subcommand(tool)
                .mut_subcommands(env_file::with_flag),
            Self::Bertbox(_) => {
                multicall_root().subcommand(env_file::with_flag(bertbox_root().subcommand(tool)))
            }
            Self::AsBertbox(_) => env_file::with_flag(bertbox_root().subcommand(tool)),
        };
        (command, run)
    }

    fn run(self, args: &[OsString]) -> ExitCode {
        if let Err(error) = load_env_files(args, || self.build().0) {
            eprintln!("Error: {error:?}");
            return ExitCode::FAILURE;
        }
        // clap snapshots `Arg::env` values when the command is built.
        let (mut command, run) = self.build();
        let mut matches = command
            .try_get_matches_from_mut(args)
            .unwrap_or_else(|error| error.exit());
        let depth = match self {
            Self::Standalone(_) | Self::AsBertbox(_) => 1,
            Self::Bertbox(_) => 2,
        };
        for _ in 0..depth {
            matches = matches
                .remove_subcommand()
                .expect("the root and `bertbox` require a subcommand")
                .1;
        }
        init_logging();
        run(&mut matches).unwrap_or_else(|error| error.format(&mut command).exit())
    }
}

/// The root `Cli` derives, without its subcommands.
fn multicall_root() -> Command {
    Command::new(APP_NAME)
        .multicall(true)
        .version(APP_VERSION)
        .propagate_version(true)
        .disable_help_subcommand(true)
        .display_name(APP_NAME)
}

/// The command `Bertbox` derives, without its tools.
fn bertbox_root() -> Command {
    Command::new(APP_NAME)
        .version(APP_VERSION)
        .propagate_version(true)
        .disable_help_subcommand(true)
        .subcommand_value_name("TOOL")
        .next_display_order(None)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .display_name(APP_NAME)
}

fn parse<T: FromArgMatches>(mut command: Command, args: &[OsString]) -> T {
    let mut matches = command
        .try_get_matches_from_mut(args)
        .unwrap_or_else(|error| error.exit());
    T::from_arg_matches_mut(&mut matches).unwrap_or_else(|error| error.format(&mut command).exit())
}
