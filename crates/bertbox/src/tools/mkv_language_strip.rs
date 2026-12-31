use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use anyhow::{Context, Result, bail};
use clap::Args as ClapArgs;
use indicatif::ProgressBar;
use tempfile::NamedTempFile;

use crate::mkvmerge::{self, Identify, Language, Track, TrackType};
use crate::tools::Tool;

const DEFAULT_LANGUAGES: [Language; 3] = [
    Language::English,
    Language::Undetermined,
    Language::NonLinguistic,
];

#[derive(ClapArgs)]
#[command(about = <Self as Tool>::ABOUT)]
pub struct MkvLanguageStrip {
    /// Language to keep. May be repeated (default: eng, und, zxx)
    #[arg(short, long = "keep", value_name = "LANGUAGE")]
    keep: Vec<String>,
    /// List the tracks that would be removed without removing them
    #[arg(short, long)]
    dryrun: bool,
    /// Remove tracks even when no audio or subtitle tracks would remain
    #[arg(short, long)]
    force: bool,
    #[arg(value_name = "PATH", required = true)]
    paths: Vec<PathBuf>,
}

impl Tool for MkvLanguageStrip {
    const ABOUT: &'static str =
        "Remove audio and subtitle tracks in other languages from Matroska files";

    fn run(self) -> Result<ExitCode> {
        run(&self)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Strip {
    path: PathBuf,
    audio: Vec<u64>,
    subtitles: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmptyTracks {
    Audio,
    Subtitles,
    Both,
}

impl EmptyTracks {
    const fn description(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Subtitles => "subtitle",
            Self::Both => "audio or subtitle",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Plan {
    Skip,
    Strip {
        audio: Vec<u64>,
        subtitles: Vec<u64>,
    },
    WouldEmpty(EmptyTracks),
}

fn run(args: &MkvLanguageStrip) -> Result<ExitCode> {
    let keep: Vec<&str> = if args.keep.is_empty() {
        DEFAULT_LANGUAGES
            .iter()
            .copied()
            .map(Language::as_str)
            .collect()
    } else {
        args.keep.iter().map(String::as_str).collect()
    };
    let files = mkvmerge::find_files(&args.paths)?;
    if files.is_empty() {
        bail!("no mkv files found");
    }

    process_files(
        files,
        &keep,
        args.force,
        args.dryrun,
        mkvmerge::identify,
        remove_tracks,
    )
}

fn process_files(
    files: Vec<PathBuf>,
    keep: &[&str],
    force: bool,
    dryrun: bool,
    mut identify: impl FnMut(&Path) -> Result<Identify>,
    mut remove: impl FnMut(&Strip) -> Result<()>,
) -> Result<ExitCode> {
    let mut pending = Vec::new();
    let mut code = ExitCode::SUCCESS;
    for path in files {
        let info = identify(&path).with_context(|| format!("identifying {}", path.display()))?;
        let plan = plan_tracks(&info.tracks, keep, force)
            .with_context(|| format!("reading the languages of {}", path.display()))?;
        match plan {
            Plan::Skip => {}
            Plan::Strip { audio, subtitles } => pending.push(Strip {
                path,
                audio,
                subtitles,
            }),
            Plan::WouldEmpty(empty) => {
                tracing::warn!(
                    "skipping {}: removing would leave no {} tracks (use --force to remove anyway)",
                    path.display(),
                    empty.description()
                );
                code = ExitCode::FAILURE;
            }
        }
    }

    if !pending.is_empty() {
        let progress = ProgressBar::new(pending.len() as u64);
        for strip in &pending {
            progress.println(describe(strip));
            if !dryrun {
                remove(strip)?;
            }
            progress.inc(1);
        }
        progress.finish();
    }
    Ok(code)
}

fn plan_tracks(tracks: &[Track], keep: &[&str], force: bool) -> Result<Plan> {
    let languages = tracks
        .iter()
        .map(Track::language)
        .collect::<Result<Vec<_>>>()?;

    let inspect = |kind: TrackType| -> (Vec<u64>, bool) {
        let mut total = 0usize;
        let mut removed = Vec::new();
        for (track, language) in tracks.iter().zip(&languages) {
            if track.kind == kind {
                total += 1;
                if !keep.contains(language) {
                    removed.push(track.id);
                }
            }
        }
        let leaves_none = total > 0 && removed.len() == total;
        (removed, leaves_none)
    };

    let (audio, audio_empty) = inspect(TrackType::Audio);
    let (subtitles, subtitles_empty) = inspect(TrackType::Subtitles);

    if !force {
        let empty = match (audio_empty, subtitles_empty) {
            (true, true) => Some(EmptyTracks::Both),
            (true, false) => Some(EmptyTracks::Audio),
            (false, true) => Some(EmptyTracks::Subtitles),
            (false, false) => None,
        };
        if let Some(empty) = empty {
            return Ok(Plan::WouldEmpty(empty));
        }
    }

    if audio.is_empty() && subtitles.is_empty() {
        Ok(Plan::Skip)
    } else {
        Ok(Plan::Strip { audio, subtitles })
    }
}

fn describe(strip: &Strip) -> String {
    let mut line = strip.path.display().to_string();
    if !strip.audio.is_empty() {
        write!(line, " (audio: {:?})", strip.audio).expect("writing to a string");
    }
    if !strip.subtitles.is_empty() {
        write!(line, " (subtitle: {:?})", strip.subtitles).expect("writing to a string");
    }
    line
}

fn remove_tracks(strip: &Strip) -> Result<()> {
    let parent = strip
        .path
        .parent()
        .context("file has no parent directory")?;
    let temp = NamedTempFile::new_in(parent)
        .with_context(|| format!("creating a temporary file in {}", parent.display()))?;
    let mut command = Command::new("mkvmerge");
    command.arg("-o").arg(temp.path());
    exclude_tracks(&mut command, "--audio-tracks", &strip.audio);
    exclude_tracks(&mut command, "--subtitle-tracks", &strip.subtitles);
    let status = command
        .arg(&strip.path)
        .stdout(Stdio::null())
        .status()
        .context("running mkvmerge")?;
    if !status.success() {
        bail!("mkvmerge failed on {}: {status}", strip.path.display());
    }
    temp.persist(&strip.path)
        .with_context(|| format!("replacing {}", strip.path.display()))?;
    Ok(())
}

fn exclude_tracks(command: &mut Command, option: &str, tracks: &[u64]) {
    if tracks.is_empty() {
        return;
    }
    let ids: Vec<String> = tracks.iter().map(u64::to_string).collect();
    command.arg(option).arg(format!("!{}", ids.join(",")));
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io;
    use std::sync::{Arc, Mutex};

    use clap::Parser;

    use super::*;
    use crate::mkvmerge::{Container, ContainerProperties, TrackProperties};

    fn track(id: u64, kind: TrackType, language: Option<&str>) -> Track {
        Track {
            id,
            codec: String::new(),
            kind,
            properties: TrackProperties {
                uid: None,
                language: language.map(str::to_owned),
                track_name: None,
            },
        }
    }

    fn identify_with(tracks: Vec<Track>) -> Identify {
        Identify {
            container: Container {
                properties: ContainerProperties::default(),
            },
            tracks,
        }
    }

    #[derive(Clone, Default)]
    struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

    impl io::Write for SharedBuffer {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("buffer lock").extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl SharedBuffer {
        fn contents(&self) -> String {
            String::from_utf8(self.0.lock().expect("buffer lock").clone()).expect("utf8 logs")
        }
    }

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: MkvLanguageStrip,
    }

    #[test]
    fn cli_accepts_short_and_long_force() {
        let short = Cli::try_parse_from(["mkv-language-strip", "-f", "a.mkv"]).expect("parse -f");
        assert!(short.args.force);

        let long =
            Cli::try_parse_from(["mkv-language-strip", "--force", "a.mkv"]).expect("parse --force");
        assert!(long.args.force);

        let default = Cli::try_parse_from(["mkv-language-strip", "a.mkv"]).expect("parse default");
        assert!(!default.args.force);
    }

    #[test]
    fn plan_skips_when_all_tracks_kept() -> Result<()> {
        let tracks = [
            track(0, TrackType::Video, Some("und")),
            track(1, TrackType::Audio, Some("eng")),
            track(2, TrackType::Subtitles, Some("eng")),
        ];
        assert_eq!(plan_tracks(&tracks, &["eng"], false)?, Plan::Skip);
        Ok(())
    }

    #[test]
    fn plan_strips_when_other_tracks_remain() -> Result<()> {
        let tracks = [
            track(0, TrackType::Video, Some("und")),
            track(1, TrackType::Audio, Some("eng")),
            track(2, TrackType::Audio, Some("jpn")),
        ];
        assert_eq!(
            plan_tracks(&tracks, &["eng"], false)?,
            Plan::Strip {
                audio: vec![2],
                subtitles: vec![],
            }
        );
        Ok(())
    }

    #[test]
    fn plan_refuses_to_remove_last_audio_without_force() -> Result<()> {
        let tracks = [
            track(0, TrackType::Video, Some("und")),
            track(1, TrackType::Audio, Some("jpn")),
            track(2, TrackType::Subtitles, Some("eng")),
        ];
        assert_eq!(
            plan_tracks(&tracks, &["eng"], false)?,
            Plan::WouldEmpty(EmptyTracks::Audio)
        );
        assert_eq!(
            plan_tracks(&tracks, &["eng"], true)?,
            Plan::Strip {
                audio: vec![1],
                subtitles: vec![],
            }
        );
        Ok(())
    }

    #[test]
    fn plan_refuses_to_remove_last_subtitle_without_force() -> Result<()> {
        let tracks = [
            track(0, TrackType::Video, Some("und")),
            track(1, TrackType::Audio, Some("eng")),
            track(2, TrackType::Audio, Some("fre")),
            track(3, TrackType::Subtitles, Some("fre")),
        ];
        assert_eq!(
            plan_tracks(&tracks, &["eng"], false)?,
            Plan::WouldEmpty(EmptyTracks::Subtitles)
        );
        assert_eq!(
            plan_tracks(&tracks, &["eng"], true)?,
            Plan::Strip {
                audio: vec![2],
                subtitles: vec![3],
            }
        );
        Ok(())
    }

    #[test]
    fn plan_refuses_to_remove_both_without_force() -> Result<()> {
        let tracks = [
            track(0, TrackType::Video, Some("und")),
            track(1, TrackType::Audio, Some("jpn")),
            track(2, TrackType::Subtitles, Some("jpn")),
        ];
        assert_eq!(
            plan_tracks(&tracks, &["eng"], false)?,
            Plan::WouldEmpty(EmptyTracks::Both)
        );
        assert_eq!(
            plan_tracks(&tracks, &["eng"], true)?,
            Plan::Strip {
                audio: vec![1],
                subtitles: vec![2],
            }
        );
        Ok(())
    }

    #[test]
    fn warns_immediately_processes_others_and_exits_nonzero() -> Result<()> {
        let bad = PathBuf::from("/tmp/bad.mkv");
        let good = PathBuf::from("/tmp/good.mkv");
        let mut files: HashMap<PathBuf, Vec<Track>> = HashMap::from([
            (
                bad.clone(),
                vec![
                    track(0, TrackType::Video, Some("und")),
                    track(1, TrackType::Audio, Some("jpn")),
                ],
            ),
            (
                good.clone(),
                vec![
                    track(0, TrackType::Video, Some("und")),
                    track(1, TrackType::Audio, Some("eng")),
                    track(2, TrackType::Audio, Some("fre")),
                ],
            ),
        ]);

        let logs = SharedBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer({
                let logs = logs.clone();
                move || logs.clone()
            })
            .finish();

        let mut warned_before_remove = false;
        let mut stripped = Vec::new();
        let code = tracing::subscriber::with_default(subscriber, || {
            process_files(
                vec![bad.clone(), good.clone()],
                &["eng"],
                false,
                false,
                |path| Ok(identify_with(files.remove(path).expect("known path"))),
                |strip| {
                    warned_before_remove = logs.contents().contains("WARN")
                        && logs.contents().contains("/tmp/bad.mkv");
                    stripped.push(strip.path.clone());
                    Ok(())
                },
            )
        })?;

        assert_eq!(code, ExitCode::FAILURE);
        assert_eq!(stripped, vec![good]);
        assert!(warned_before_remove);
        assert!(logs.contents().contains("no audio tracks"));
        Ok(())
    }

    #[test]
    fn force_processes_all_without_warning_and_exits_zero() -> Result<()> {
        let bad = PathBuf::from("/tmp/bad.mkv");
        let good = PathBuf::from("/tmp/good.mkv");
        let mut files: HashMap<PathBuf, Vec<Track>> = HashMap::from([
            (
                bad.clone(),
                vec![
                    track(0, TrackType::Video, Some("und")),
                    track(1, TrackType::Audio, Some("jpn")),
                ],
            ),
            (
                good.clone(),
                vec![
                    track(0, TrackType::Video, Some("und")),
                    track(1, TrackType::Audio, Some("eng")),
                    track(2, TrackType::Audio, Some("fre")),
                ],
            ),
        ]);

        let logs = SharedBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer({
                let logs = logs.clone();
                move || logs.clone()
            })
            .finish();

        let mut stripped = Vec::new();
        let code = tracing::subscriber::with_default(subscriber, || {
            process_files(
                vec![bad.clone(), good.clone()],
                &["eng"],
                true,
                false,
                |path| Ok(identify_with(files.remove(path).expect("known path"))),
                |strip| {
                    stripped.push(strip.path.clone());
                    Ok(())
                },
            )
        })?;

        assert_eq!(code, ExitCode::SUCCESS);
        assert_eq!(stripped, vec![bad, good]);
        assert_eq!(logs.contents(), "");
        Ok(())
    }

    #[test]
    fn dryrun_warns_and_exits_nonzero_without_removing() -> Result<()> {
        let bad = PathBuf::from("/tmp/bad.mkv");
        let good = PathBuf::from("/tmp/good.mkv");
        let mut files: HashMap<PathBuf, Vec<Track>> = HashMap::from([
            (
                bad.clone(),
                vec![
                    track(0, TrackType::Video, Some("und")),
                    track(1, TrackType::Audio, Some("eng")),
                    track(2, TrackType::Subtitles, Some("fre")),
                ],
            ),
            (
                good.clone(),
                vec![
                    track(0, TrackType::Video, Some("und")),
                    track(1, TrackType::Audio, Some("eng")),
                    track(2, TrackType::Audio, Some("fre")),
                ],
            ),
        ]);

        let logs = SharedBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer({
                let logs = logs.clone();
                move || logs.clone()
            })
            .finish();

        let mut removed = Vec::new();
        let code = tracing::subscriber::with_default(subscriber, || {
            process_files(
                vec![bad, good],
                &["eng"],
                false,
                true,
                |path| Ok(identify_with(files.remove(path).expect("known path"))),
                |strip| {
                    removed.push(strip.path.clone());
                    Ok(())
                },
            )
        })?;

        assert_eq!(code, ExitCode::FAILURE);
        assert_eq!(removed, Vec::<PathBuf>::new());
        assert!(logs.contents().contains("no subtitle tracks"));
        Ok(())
    }
}
