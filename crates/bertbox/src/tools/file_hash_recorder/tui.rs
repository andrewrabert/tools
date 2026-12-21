//! The terminal UI: the recorded tree, the duplicate groups, update and verify.

use std::collections::BTreeSet;
use std::io::{self, IsTerminal};
use std::mem;
use std::num::NonZeroUsize;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use ratatui::crossterm::event::{
    self, Event as Input, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Cell, Clear, Gauge, List, ListState, Paragraph, Row as TableRow, Table, TableState,
    Tabs, Wrap,
};
use ratatui::{DefaultTerminal, Frame};

use crate::tools::file_hash_recorder::Recording;
use crate::tools::file_hash_recorder::archive::Extraction;
use crate::tools::file_hash_recorder::browse::{
    Browsed, Detail, DuplicateRow, Entry, Fold, Row, bytes, modified,
};
use crate::tools::file_hash_recorder::config::{
    ArchivePolicy, Naming, OnError, Rehash, UpdateOptions,
};
use crate::tools::file_hash_recorder::db::Scope;
use crate::tools::file_hash_recorder::update::{self, Event, Summary};
use crate::tools::file_hash_recorder::verify;

const TICK: Duration = Duration::from_millis(100);
const PAGE: isize = 10;

const HELP: &str = "\
Everywhere
  1-4 Tab S-Tab   switch tab         r F5   read the records again
  j k ↑ ↓ PgUp PgDn Home End  move   ?      these keys
  q               quit               Ctrl-C quit at once

Records (the recorded files as a tree)
  → l Enter  open a directory or an archive
  ← h        close it, or go to what it is listed under
  [          close everything
  /          list the files whose name contains what you type
  Enter      on a listed file: show it in the tree
  Esc        leave the list for the tree
  d          go to the next file with the same size and hashes

Duplicates (files with the same size and hashes)
  Enter      show the file in the tree

Update (hash the files into the database)
  j k        choose an option      ← → Space  change it
  u Enter    update                PgUp PgDn  scroll the skipped files

Verify (hash the recorded files against their records)
  v Enter    verify                j k PgUp PgDn  scroll the mismatches";

/// Work the UI asks of the worker.
#[derive(Clone, Copy)]
enum Job {
    /// Read the records, without creating or changing the database.
    Read,
    Update(UpdateOptions),
    Verify,
}

/// What the worker reports of its jobs. Each job ends with `Read`, `Updated` or `Verified`.
enum Report {
    Read(Result<Browsed>),
    /// The files the running update will hash, or the running verify will check.
    Planned(usize),
    /// A file that starts being hashed.
    Hashing(PathBuf),
    /// One planned file is done.
    Finished,
    /// A file an update skipped, or a way a file differs from its record.
    Problem(String),
    Updated(Result<Summary>),
    Verified(Result<()>),
}

impl Recording {
    /// The records in the scope of the root, read without creating or changing the database.
    fn browsed(&self) -> Result<Browsed> {
        let scope = match self.scope()? {
            Scope::All => "every recorded file".to_owned(),
            Scope::Under(directory) => directory,
            Scope::File(name) => name,
            Scope::Outside => "nothing: the path is outside the database directory".to_owned(),
        };
        Ok(Browsed::of(scope, self.records()?))
    }

    /// Does a job, reporting each step.
    fn work(&self, job: Job, report: &(impl Fn(Report) + Sync)) {
        match job {
            Job::Read => report(Report::Read(self.browsed())),
            Job::Update(options) => {
                let summary = self.with(|db, scope, records| {
                    let plan =
                        update::plan(db, &self.root, scope, &records, &options, Naming::Relative)?;
                    report(Report::Planned(plan.files()));
                    plan.apply(db, &options, |event| match event {
                        Event::Hashing(path) => report(Report::Hashing(path.to_path_buf())),
                        Event::Hashed => report(Report::Finished),
                        Event::Skipped(error) => report(Report::Problem(format!("{error:#}"))),
                    })
                });
                report(Report::Updated(summary));
            }
            Job::Verify => {
                let verified = self.records().map(|records| {
                    report(Report::Planned(records.len()));
                    verify::run(&records, self.db_dir(), |path, mismatches| {
                        report(Report::Hashing(path.to_path_buf()));
                        for mismatch in mismatches {
                            report(Report::Problem(mismatch.to_string()));
                        }
                        report(Report::Finished);
                    });
                });
                report(Report::Verified(verified));
            }
        }
    }
}

/// Takes over the terminal to browse the records of `recording` and to update and verify
/// them, until quit. The update starts from `options`.
pub fn run(recording: Recording, options: UpdateOptions) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        bail!("the tui needs a terminal");
    }
    let (jobs, queue) = mpsc::channel::<Job>();
    let (report, reports) = mpsc::channel();
    let mut app = App {
        jobs,
        reports,
        database: recording.db_path.display().to_string(),
        root: recording.root.display().to_string(),
        activity: Activity::Idle,
        tab: Tab::Records,
        browsed: None,
        open: BTreeSet::new(),
        filter: String::new(),
        keys: Keys::Command,
        rows: Vec::new(),
        on_row: Cursor::default(),
        on_duplicate: Cursor::default(),
        options,
        on_setting: Cursor::default(),
        update: None,
        verify: None,
        notice: None,
        quit_armed: false,
        done: false,
    };
    thread::spawn(move || {
        for job in queue {
            recording.work(job, &|reported| {
                // The UI has quit when nothing hears the report.
                drop(report.send(reported));
            });
        }
    });
    let mut terminal = ratatui::try_init().context("starting the terminal UI")?;
    let result = app.run(&mut terminal);
    ratatui::restore();
    result
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Records,
    Duplicates,
    Update,
    Verify,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Records, Self::Duplicates, Self::Update, Self::Verify];
}

/// What the keys the user presses do.
#[derive(Clone, Copy)]
enum Keys {
    Command,
    /// They are typed into the filter of the tree.
    Filter,
    /// Any of them closes the list of keys.
    Help,
}

#[derive(Clone, Copy)]
enum Activity {
    Idle,
    Reading,
    Updating,
    Verifying,
}

/// Which way an update option is changed.
#[derive(Clone, Copy)]
enum Step {
    Next,
    Previous,
}

/// An update option, as the Update tab lists and changes it.
#[derive(Clone, Copy)]
enum Setting {
    Rehash,
    Archives,
    Jobs,
    OnError,
}

impl Setting {
    const ALL: [Self; 4] = [Self::Rehash, Self::Archives, Self::Jobs, Self::OnError];

    const fn label(self) -> &'static str {
        match self {
            Self::Rehash => "Hash",
            Self::Archives => "Archive contents are",
            Self::Jobs => "Files hashed at once",
            Self::OnError => "A file that cannot be hashed",
        }
    }

    fn value(self, options: &UpdateOptions) -> String {
        match self {
            Self::Rehash => match options.rehash {
                Rehash::Changed => "the new files and the files whose size or mtime changed",
                Rehash::Everything => "every file",
            }
            .to_owned(),
            Self::Archives => match options.archives {
                ArchivePolicy::Ignore => "ignored",
                ArchivePolicy::Record(Extraction::TempDir) => {
                    "recorded by extracting each archive to a temporary directory"
                }
                ArchivePolicy::Record(Extraction::Stream) => {
                    "recorded by streaming each file out of its archive"
                }
            }
            .to_owned(),
            Self::Jobs => options.jobs.to_string(),
            Self::OnError => match options.on_error {
                OnError::Abort => "aborts the update",
                OnError::Skip => "is skipped",
            }
            .to_owned(),
        }
    }

    /// `options` with this option changed to its next value, or its previous one.
    fn changed(self, options: UpdateOptions, step: Step) -> UpdateOptions {
        match self {
            Self::Rehash => UpdateOptions {
                rehash: match options.rehash {
                    Rehash::Changed => Rehash::Everything,
                    Rehash::Everything => Rehash::Changed,
                },
                ..options
            },
            Self::Archives => UpdateOptions {
                archives: match (options.archives, step) {
                    (ArchivePolicy::Ignore, Step::Next)
                    | (ArchivePolicy::Record(Extraction::Stream), Step::Previous) => {
                        ArchivePolicy::Record(Extraction::TempDir)
                    }
                    (ArchivePolicy::Record(Extraction::TempDir), Step::Next)
                    | (ArchivePolicy::Ignore, Step::Previous) => {
                        ArchivePolicy::Record(Extraction::Stream)
                    }
                    (ArchivePolicy::Record(Extraction::Stream), Step::Next)
                    | (ArchivePolicy::Record(Extraction::TempDir), Step::Previous) => {
                        ArchivePolicy::Ignore
                    }
                },
                ..options
            },
            Self::Jobs => UpdateOptions {
                jobs: match step {
                    Step::Next => options.jobs.saturating_add(1),
                    Step::Previous => {
                        NonZeroUsize::new(options.jobs.get() - 1).unwrap_or(NonZeroUsize::MIN)
                    }
                },
                ..options
            },
            Self::OnError => UpdateOptions {
                on_error: match options.on_error {
                    OnError::Abort => OnError::Skip,
                    OnError::Skip => OnError::Abort,
                },
                ..options
            },
        }
    }
}

/// The line of a list the user is on, and the first line shown.
#[derive(Default)]
struct Cursor {
    line: usize,
    top: usize,
}

impl Cursor {
    fn move_by(&mut self, by: isize, lines: usize) {
        self.line = self
            .line
            .saturating_add_signed(by)
            .min(lines.saturating_sub(1));
    }

    /// The lines shown in `height` rows of a list of `lines`, scrolled to keep the line the
    /// user is on among them.
    fn shown(&mut self, height: usize, lines: usize) -> Range<usize> {
        self.line = self.line.min(lines.saturating_sub(1));
        self.top = self
            .top
            .max((self.line + 1).saturating_sub(height))
            .min(self.line);
        self.top..self.top.saturating_add(height).min(lines)
    }
}

/// How far an update or a verify has come.
#[derive(Default)]
struct Progress {
    planned: Option<usize>,
    finished: usize,
    hashing: Option<PathBuf>,
    problems: Vec<String>,
    /// The first problem shown.
    top: usize,
    /// Whether the user scrolled the problems, so that the newest is no longer followed.
    held: bool,
}

impl Progress {
    const fn scroll(&mut self, by: isize) {
        self.top = self.top.saturating_add_signed(by);
        self.held = by != isize::MAX;
    }

    /// Draws the progress, then `outcome`, then the problems under the title `problems`.
    fn draw(&mut self, frame: &mut Frame, area: Rect, outcome: Line, problems: &str) {
        let [gauge, hashing, state, list] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        match self.planned {
            Some(planned) => {
                let percent = (self.finished * 100)
                    .checked_div(planned)
                    .map_or(100, |percent| {
                        u16::try_from(percent.min(100)).unwrap_or(100)
                    });
                frame.render_widget(
                    Gauge::default()
                        .percent(percent)
                        .label(format!("{} of {planned} files", self.finished))
                        .gauge_style(Style::new().fg(Color::Cyan)),
                    gauge,
                );
            }
            None => frame.render_widget(Line::from("walking the files").dim(), gauge),
        }
        if let Some(path) = &self.hashing {
            frame.render_widget(Line::from(path.display().to_string()).dim(), hashing);
        }
        frame.render_widget(outcome, state);
        let height = usize::from(list.height.saturating_sub(2));
        let newest = self.problems.len().saturating_sub(height);
        self.top = if self.held {
            self.top.min(newest)
        } else {
            newest
        };
        let lines: Vec<Line> = self
            .problems
            .iter()
            .skip(self.top)
            .take(height)
            .map(|problem| Line::from(problem.as_str()))
            .collect();
        let title = format!(" {problems} ({}) ", self.problems.len());
        frame.render_widget(
            Paragraph::new(lines).block(Block::bordered().title(title)),
            list,
        );
    }
}

/// An update or a verify the user started, running until it has an outcome.
struct Task<R> {
    progress: Progress,
    outcome: Option<Result<R, String>>,
}

impl<R> Task<R> {
    fn started() -> Self {
        Self {
            progress: Progress::default(),
            outcome: None,
        }
    }

    fn ended(&mut self, outcome: Result<R>) {
        self.progress.hashing = None;
        self.outcome = Some(outcome.map_err(|error| format!("{error:#}")));
    }
}

struct App {
    jobs: Sender<Job>,
    reports: Receiver<Report>,
    database: String,
    root: String,
    activity: Activity,
    tab: Tab,
    /// The records, once read, or why they could not be read.
    browsed: Option<Result<Browsed, String>>,
    /// The directories and archives the user unfolded in the tree.
    open: BTreeSet<Entry>,
    filter: String,
    keys: Keys,
    /// The lines of the tree, or of the files the filter lists.
    rows: Vec<Row>,
    on_row: Cursor,
    on_duplicate: Cursor,
    options: UpdateOptions,
    on_setting: Cursor,
    update: Option<Task<Summary>>,
    verify: Option<Task<()>>,
    notice: Option<String>,
    /// Whether the next quit abandons the running job.
    quit_armed: bool,
    done: bool,
}

impl App {
    fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        self.start(Job::Read)?;
        while !self.done {
            terminal
                .draw(|frame| self.draw(frame))
                .context("drawing the terminal UI")?;
            if event::poll(TICK).context("reading terminal input")? {
                match event::read().context("reading terminal input")? {
                    Input::Key(key) if key.kind == KeyEventKind::Press => self.key(key)?,
                    _ => {}
                }
            }
            loop {
                match self.reports.try_recv() {
                    Ok(report) => self.receive(report)?,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => bail!("the worker stopped"),
                }
            }
        }
        Ok(())
    }

    /// Asks the worker for a job. It does one job at a time, in the order they are asked.
    fn start(&mut self, job: Job) -> Result<()> {
        self.activity = match job {
            Job::Read => Activity::Reading,
            Job::Update(_) => {
                self.update = Some(Task::started());
                Activity::Updating
            }
            Job::Verify => {
                self.verify = Some(Task::started());
                Activity::Verifying
            }
        };
        self.jobs
            .send(job)
            .map_err(|_| anyhow!("the worker stopped"))
    }

    /// Starts a job the user asked for, unless one is running.
    fn ask(&mut self, job: Job) -> Result<()> {
        let busy = match self.activity {
            Activity::Idle => return self.start(job),
            Activity::Reading => "the records are being read",
            Activity::Updating => "an update is running",
            Activity::Verifying => "a verify is running",
        };
        self.notice = Some(format!("{busy}: wait for it to end"));
        Ok(())
    }

    fn running(&mut self) -> Option<&mut Progress> {
        match self.activity {
            Activity::Updating => self.update.as_mut().map(|task| &mut task.progress),
            Activity::Verifying => self.verify.as_mut().map(|task| &mut task.progress),
            Activity::Idle | Activity::Reading => None,
        }
    }

    fn receive(&mut self, report: Report) -> Result<()> {
        match report {
            Report::Read(browsed) => {
                self.browsed = Some(browsed.map_err(|error| format!("{error:#}")));
                self.activity = Activity::Idle;
                self.list();
            }
            Report::Planned(files) => {
                if let Some(progress) = self.running() {
                    progress.planned = Some(files);
                }
            }
            Report::Hashing(path) => {
                if let Some(progress) = self.running() {
                    progress.hashing = Some(path);
                }
            }
            Report::Finished => {
                if let Some(progress) = self.running() {
                    progress.finished += 1;
                }
            }
            Report::Problem(problem) => {
                if let Some(progress) = self.running() {
                    progress.problems.push(problem);
                }
            }
            Report::Updated(summary) => {
                if let Some(task) = &mut self.update {
                    task.ended(summary);
                }
                self.start(Job::Read)?;
            }
            Report::Verified(verified) => {
                if let Some(task) = &mut self.verify {
                    task.ended(verified);
                }
                self.activity = Activity::Idle;
            }
        }
        Ok(())
    }

    /// Lists the lines of the tree again, after the records, the folds or the filter changed,
    /// staying on the entry the user is on when it is still listed.
    fn list(&mut self) {
        let on = self.rows.get(self.on_row.line).map(|row| row.entry.clone());
        self.rows = match &self.browsed {
            Some(Ok(browsed)) => browsed.rows(&self.open, &self.filter),
            Some(Err(_)) | None => Vec::new(),
        };
        if let Some(entry) = on {
            self.go_to(&entry);
        }
    }

    /// Moves to the line of `entry`, when the tree lists it.
    fn go_to(&mut self, entry: &Entry) {
        if let Some(line) = self.rows.iter().position(|row| row.entry == *entry) {
            self.on_row.line = line;
        }
    }

    /// Shows a recorded file in the tree, unfolding the directories that enclose it.
    fn reveal(&mut self, name: &str) {
        self.tab = Tab::Records;
        self.filter.clear();
        self.open.extend(Entry::enclosing(name));
        self.list();
        self.go_to(&Entry::File(name.to_owned()));
    }

    fn move_by(&mut self, by: isize) {
        match (self.tab, &self.browsed) {
            (Tab::Records, _) => self.on_row.move_by(by, self.rows.len()),
            (Tab::Duplicates, Some(Ok(browsed))) => {
                self.on_duplicate.move_by(by, browsed.duplicate_rows.len());
            }
            (Tab::Duplicates, _) => {}
            (Tab::Update, _) if matches!(by, -1 | 1) => {
                self.on_setting.move_by(by, Setting::ALL.len());
            }
            (Tab::Update, _) => {
                if let Some(task) = &mut self.update {
                    task.progress.scroll(by);
                }
            }
            (Tab::Verify, _) => {
                if let Some(task) = &mut self.verify {
                    task.progress.scroll(by);
                }
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Result<()> {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.done = true;
            return Ok(());
        }
        self.notice = None;
        let quit_armed = mem::take(&mut self.quit_armed);
        match self.keys {
            Keys::Command => {}
            Keys::Help => {
                self.keys = Keys::Command;
                return Ok(());
            }
            Keys::Filter => {
                match key.code {
                    KeyCode::Enter => self.keys = Keys::Command,
                    KeyCode::Esc => {
                        self.keys = Keys::Command;
                        self.filter.clear();
                    }
                    KeyCode::Backspace => {
                        self.filter.pop();
                    }
                    KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        self.filter.clear();
                    }
                    KeyCode::Char(typed) => self.filter.push(typed),
                    _ => {}
                }
                self.list();
                return Ok(());
            }
        }
        match key.code {
            KeyCode::Char('q') => match (self.activity, quit_armed) {
                (Activity::Updating | Activity::Verifying, false) => {
                    self.quit_armed = true;
                    self.notice =
                        Some("a job is running: q again quits and abandons it".to_owned());
                }
                _ => self.done = true,
            },
            KeyCode::Char('?') => self.keys = Keys::Help,
            KeyCode::Tab => {
                self.tab = Tab::ALL[(self.tab as usize + 1) % Tab::ALL.len()];
            }
            KeyCode::BackTab => {
                self.tab = Tab::ALL[(self.tab as usize + Tab::ALL.len() - 1) % Tab::ALL.len()];
            }
            KeyCode::Char('1') => self.tab = Tab::Records,
            KeyCode::Char('2') => self.tab = Tab::Duplicates,
            KeyCode::Char('3') => self.tab = Tab::Update,
            KeyCode::Char('4') => self.tab = Tab::Verify,
            KeyCode::Char('r') | KeyCode::F(5) => self.ask(Job::Read)?,
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::PageUp => self.move_by(-PAGE),
            KeyCode::PageDown => self.move_by(PAGE),
            KeyCode::Home => self.move_by(isize::MIN),
            KeyCode::End => self.move_by(isize::MAX),
            code => match self.tab {
                Tab::Records => self.records_key(code),
                Tab::Duplicates => self.duplicates_key(code),
                Tab::Update => self.update_key(code)?,
                Tab::Verify => {
                    if matches!(code, KeyCode::Char('v') | KeyCode::Enter) {
                        self.ask(Job::Verify)?;
                    }
                }
            },
        }
        Ok(())
    }

    fn records_key(&mut self, code: KeyCode) {
        let on = self
            .rows
            .get(self.on_row.line)
            .map(|row| (row.entry.clone(), row.fold));
        match (code, on) {
            (KeyCode::Char('/'), _) => self.keys = Keys::Filter,
            (KeyCode::Esc, _) => {
                self.filter.clear();
                self.list();
            }
            (KeyCode::Char('['), _) => {
                self.open.clear();
                self.list();
            }
            (KeyCode::Enter, Some((Entry::File(name), _))) if !self.filter.is_empty() => {
                self.reveal(&name);
            }
            (KeyCode::Right | KeyCode::Char('l') | KeyCode::Enter, Some((entry, Fold::Closed))) => {
                self.open.insert(entry);
                self.list();
            }
            (KeyCode::Left | KeyCode::Char('h') | KeyCode::Enter, Some((entry, Fold::Open))) => {
                self.open.remove(&entry);
                self.list();
            }
            (KeyCode::Left | KeyCode::Char('h'), Some((entry, Fold::Closed | Fold::Leaf))) => {
                if let Some(parent) = entry.parent() {
                    self.go_to(&parent);
                }
            }
            (KeyCode::Char('d'), Some((Entry::File(name), _))) => {
                let next = match &self.browsed {
                    Some(Ok(browsed)) => browsed.duplicate_after(&name).map(str::to_owned),
                    Some(Err(_)) | None => None,
                };
                match next {
                    Some(next) => self.reveal(&next),
                    None => {
                        self.notice = Some(format!("no duplicate of {name} is recorded"));
                    }
                }
            }
            _ => {}
        }
    }

    fn duplicates_key(&mut self, code: KeyCode) {
        let (KeyCode::Enter, Some(Ok(browsed))) = (code, &self.browsed) else {
            return;
        };
        let name = browsed
            .duplicate_rows
            .get(self.on_duplicate.line)
            .and_then(|row| match *row {
                DuplicateRow::Group(group) => browsed.duplicates.get(group)?.names.first(),
                DuplicateRow::File { group, file } => {
                    browsed.duplicates.get(group)?.names.get(file)
                }
            })
            .cloned();
        if let Some(name) = name {
            self.reveal(&name);
        }
    }

    fn update_key(&mut self, code: KeyCode) -> Result<()> {
        let step = match code {
            KeyCode::Char('u') | KeyCode::Enter => return self.ask(Job::Update(self.options)),
            KeyCode::Left | KeyCode::Char('h') => Step::Previous,
            KeyCode::Right | KeyCode::Char('l' | ' ') => Step::Next,
            _ => return Ok(()),
        };
        if let Some(setting) = Setting::ALL.get(self.on_setting.line) {
            self.options = setting.changed(self.options, step);
        }
        Ok(())
    }

    fn draw(&mut self, frame: &mut Frame) {
        let [tabs, main, status, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let titles = Tab::ALL.map(|tab| match (tab, &self.browsed) {
            (Tab::Records, _) => "1 Records".to_owned(),
            (Tab::Duplicates, Some(Ok(browsed))) => {
                format!("2 Duplicates ({})", browsed.duplicates.len())
            }
            (Tab::Duplicates, _) => "2 Duplicates".to_owned(),
            (Tab::Update, _) => "3 Update".to_owned(),
            (Tab::Verify, _) => "4 Verify".to_owned(),
        });
        frame.render_widget(
            Tabs::new(titles)
                .select(self.tab as usize)
                .highlight_style(Style::new().bold().reversed())
                .divider("│"),
            tabs,
        );
        match self.tab {
            Tab::Records => self.draw_records(frame, main),
            Tab::Duplicates => self.draw_duplicates(frame, main),
            Tab::Update => self.draw_update(frame, main),
            Tab::Verify => self.draw_verify(frame, main),
        }
        self.draw_status(frame, status);
        self.draw_footer(frame, footer);
        if matches!(self.keys, Keys::Help) {
            let keys = frame.area().centered(
                Constraint::Length(74),
                Constraint::Length(u16::try_from(HELP.lines().count() + 2).unwrap_or(u16::MAX)),
            );
            frame.render_widget(Clear, keys);
            frame.render_widget(
                Paragraph::new(HELP).block(Block::bordered().title(" Keys · any key closes ")),
                keys,
            );
        }
    }

    /// What stands in for the records while there are none to browse.
    fn draw_unread(&self, frame: &mut Frame, area: Rect) {
        let lines = match &self.browsed {
            Some(Err(error)) => vec![
                Line::from(error.as_str()).fg(Color::Red),
                Line::default(),
                Line::from(
                    "Update (3) records the scope and creates the database if it is missing.",
                ),
            ],
            Some(Ok(_)) | None => vec![Line::from("Reading the records…").dim()],
        };
        frame.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(Block::bordered()),
            area,
        );
    }

    fn draw_records(&mut self, frame: &mut Frame, area: Rect) {
        let [tree, recorded] =
            Layout::horizontal([Constraint::Percentage(60), Constraint::Percentage(40)])
                .areas(area);
        let shown = self
            .on_row
            .shown(usize::from(tree.height.saturating_sub(3)), self.rows.len());
        match &self.browsed {
            Some(Ok(browsed)) => {
                self.draw_tree(frame, tree, browsed, shown);
                self.draw_recorded(frame, recorded, browsed);
            }
            Some(Err(_)) | None => self.draw_unread(frame, area),
        }
    }

    /// The `shown` lines of the recorded tree, or of the files the filter lists.
    fn draw_tree(&self, frame: &mut Frame, tree: Rect, browsed: &Browsed, shown: Range<usize>) {
        let lines: Vec<TableRow> = self
            .rows
            .get(shown.clone())
            .unwrap_or_default()
            .iter()
            .map(|row| {
                let fold = match row.fold {
                    Fold::Open => "▾ ",
                    Fold::Closed => "▸ ",
                    Fold::Leaf => "  ",
                };
                let name = format!("{}{fold}{}", "  ".repeat(usize::from(row.depth)), row.name);
                let files = row
                    .files
                    .map_or_else(String::new, |files| files.to_string());
                let line = TableRow::new([
                    Cell::from(name),
                    Cell::from(Line::from(bytes(row.size)).right_aligned()),
                    Cell::from(Line::from(files).right_aligned()),
                    Cell::from(row.mtime.map_or_else(String::new, modified)),
                ]);
                match row.entry {
                    Entry::Directory(_) => line.bold(),
                    Entry::File(_) => line,
                    Entry::Member { .. } => line.fg(Color::Cyan),
                }
            })
            .collect();
        let title = if self.filter.is_empty() {
            format!(" {} ", browsed.scope)
        } else {
            format!(
                " {} · {} files with {:?} in their name ",
                browsed.scope,
                self.rows.len(),
                self.filter
            )
        };
        let table = Table::new(
            lines,
            [
                Constraint::Fill(1),
                Constraint::Length(10),
                Constraint::Length(7),
                Constraint::Length(19),
            ],
        )
        .header(
            TableRow::new([
                Cell::from("Name"),
                Cell::from(Line::from("Size").right_aligned()),
                Cell::from(Line::from("Files").right_aligned()),
                Cell::from("Modified"),
            ])
            .style(Style::new().bold().underlined()),
        )
        .row_highlight_style(Style::new().reversed())
        .column_spacing(1)
        .block(Block::bordered().title(title));
        let mut on = TableState::default()
            .with_selected((!shown.is_empty()).then(|| self.on_row.line - shown.start));
        frame.render_stateful_widget(table, tree, &mut on);
    }

    /// What is recorded for the line of the tree the user is on.
    fn draw_recorded(&self, frame: &mut Frame, recorded: Rect, browsed: &Browsed) {
        let detail = self
            .rows
            .get(self.on_row.line)
            .and_then(|row| browsed.detail(&row.entry));
        let (heading, names, fingerprint, more) = match detail {
            None => ("Nothing is recorded here", Vec::new(), None, Vec::new()),
            Some(Detail::Directory { path, directory }) => (
                "Directory",
                vec![Line::from(path)],
                None,
                vec![Line::from(format!(
                    "{} ({} bytes) in {} recorded files",
                    bytes(directory.size),
                    directory.size,
                    directory.recorded
                ))],
            ),
            Some(Detail::File {
                name,
                record,
                duplicates,
            }) => {
                let mut more = Vec::new();
                if !record.archive_contents.is_empty() {
                    more.push(Line::default());
                    more.push(Line::from(format!(
                        "Archive contents: {} files recorded",
                        record.archive_contents.len()
                    )));
                }
                if let Some(group) = duplicates {
                    more.push(Line::default());
                    more.push(
                        Line::from(format!(
                            "In a duplicate group of {} files (d goes to the next)",
                            group.names.len()
                        ))
                        .bold(),
                    );
                    more.extend(
                        group
                            .names
                            .iter()
                            .filter(|other| *other != name)
                            .map(|other| Line::from(other.as_str())),
                    );
                }
                (
                    "Recorded file",
                    vec![Line::from(name)],
                    Some(&record.fingerprint),
                    more,
                )
            }
            Some(Detail::Member {
                archive,
                name,
                fingerprint,
            }) => (
                "File in an archive",
                vec![Line::from(name), Line::from(format!("in {archive}"))],
                Some(fingerprint),
                Vec::new(),
            ),
        };
        let mut lines = vec![Line::from(heading).bold()];
        lines.extend(names);
        lines.push(Line::default());
        if let Some(fingerprint) = fingerprint {
            lines.push(Line::from(format!(
                "size      {} ({} bytes)",
                bytes(fingerprint.stamp.size),
                fingerprint.stamp.size
            )));
            lines.push(Line::from(format!(
                "modified  {}",
                modified(fingerprint.stamp.mtime)
            )));
            lines.extend(
                fingerprint
                    .hashes
                    .named()
                    .map(|(algorithm, hash)| Line::from(format!("{algorithm:<10}{hash}"))),
            );
        }
        lines.extend(more);
        frame.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(Block::bordered().title(" Recorded ")),
            recorded,
        );
    }

    fn draw_duplicates(&mut self, frame: &mut Frame, area: Rect) {
        let Some(Ok(browsed)) = &self.browsed else {
            self.draw_unread(frame, area);
            return;
        };
        let shown = self.on_duplicate.shown(
            usize::from(area.height.saturating_sub(2)),
            browsed.duplicate_rows.len(),
        );
        let lines: Vec<Line> = browsed
            .duplicate_rows
            .get(shown.clone())
            .unwrap_or_default()
            .iter()
            .filter_map(|row| match *row {
                DuplicateRow::Group(group) => {
                    let group = browsed.duplicates.get(group)?;
                    Some(
                        Line::from(format!(
                            "{} files of {} each, {} freed by keeping one",
                            group.names.len(),
                            bytes(group.size),
                            bytes(group.reclaimable())
                        ))
                        .bold(),
                    )
                }
                DuplicateRow::File { group, file } => {
                    let name = browsed.duplicates.get(group)?.names.get(file)?;
                    Some(Line::from(format!("  {name}")))
                }
            })
            .collect();
        let title = format!(
            " {} duplicate groups · {} freed by keeping one file of each ",
            browsed.duplicates.len(),
            bytes(browsed.reclaimable())
        );
        let list = List::new(lines)
            .highlight_style(Style::new().reversed())
            .block(Block::bordered().title(title));
        let mut on = ListState::default()
            .with_selected((!shown.is_empty()).then(|| self.on_duplicate.line - shown.start));
        frame.render_stateful_widget(list, area, &mut on);
    }

    fn draw_update(&mut self, frame: &mut Frame, area: Rect) {
        let [settings, progress] = Layout::vertical([
            Constraint::Length(u16::try_from(Setting::ALL.len() + 2).unwrap_or(u16::MAX)),
            Constraint::Fill(1),
        ])
        .areas(area);
        let lines = Setting::ALL.map(|setting| {
            Line::from(vec![
                Span::raw(format!("{:<30}", setting.label())),
                Span::raw(setting.value(&self.options)).bold(),
            ])
        });
        let list = List::new(lines)
            .highlight_style(Style::new().reversed())
            .block(Block::bordered().title(format!(" Update {} ", self.root)));
        let mut on = ListState::default().with_selected(Some(self.on_setting.line));
        frame.render_stateful_widget(list, settings, &mut on);
        let Some(task) = &mut self.update else {
            frame.render_widget(Line::from("No update has run: u updates.").dim(), progress);
            return;
        };
        let outcome = match &task.outcome {
            None => Line::from("updating…"),
            Some(Ok(summary)) => Line::from(format!(
                "recorded {}, skipped {}, unchanged {}, forgot {} whose file is gone",
                summary.recorded, summary.skipped, summary.unchanged, summary.removed
            ))
            .fg(Color::Green),
            Some(Err(error)) => Line::from(error.as_str()).fg(Color::Red),
        };
        task.progress
            .draw(frame, progress, outcome, "Skipped files");
    }

    fn draw_verify(&mut self, frame: &mut Frame, area: Rect) {
        let Some(task) = &mut self.verify else {
            frame.render_widget(
                Line::from(format!(
                    "No verify has run: v hashes the recorded files of {} against their records.",
                    self.root
                ))
                .dim(),
                area,
            );
            return;
        };
        let outcome = match (&task.outcome, task.progress.problems.len()) {
            (None, _) => Line::from("verifying…"),
            (Some(Ok(())), 0) => {
                Line::from("every recorded file matches its record").fg(Color::Green)
            }
            (Some(Ok(())), mismatches) => {
                Line::from(format!("verification failed: {mismatches} mismatches")).fg(Color::Red)
            }
            (Some(Err(error)), _) => Line::from(error.as_str()).fg(Color::Red),
        };
        task.progress.draw(frame, area, outcome, "Mismatches");
    }

    fn draw_status(&self, frame: &mut Frame, area: Rect) {
        let recorded = match &self.browsed {
            Some(Ok(browsed)) => format!(
                "{} · {} files recorded, {}",
                self.database,
                browsed.tree.recorded,
                bytes(browsed.tree.size)
            ),
            Some(Err(_)) | None => self.database.clone(),
        };
        let width = u16::try_from(recorded.chars().count()).unwrap_or(u16::MAX);
        let [left, right] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(width)]).areas(area);
        let state = match (&self.notice, self.activity) {
            (Some(notice), _) => Line::from(notice.as_str()).fg(Color::Yellow).bold(),
            (None, Activity::Idle) => Line::default(),
            (None, Activity::Reading) => Line::from("reading the records…"),
            (None, Activity::Updating) => Line::from("updating…"),
            (None, Activity::Verifying) => Line::from("verifying…"),
        };
        frame.render_widget(state, left);
        frame.render_widget(Line::from(recorded).dim(), right);
    }

    fn draw_footer(&self, frame: &mut Frame, area: Rect) {
        if matches!(self.keys, Keys::Filter) {
            let line = Line::from(vec![
                "/".bold(),
                Span::raw(self.filter.as_str()),
                "▏  Enter keep · Esc clear".dim(),
            ]);
            frame.render_widget(line, area);
            return;
        }
        let hints = match (self.tab, self.filter.is_empty()) {
            (Tab::Records, true) => "←→ fold · [ close all · / filter · d next duplicate",
            (Tab::Records, false) => "Enter show in the tree · / filter · Esc back to the tree",
            (Tab::Duplicates, _) => "Enter show in the tree",
            (Tab::Update, _) => "j/k option · ←→ change · u update · PgUp/PgDn skipped files",
            (Tab::Verify, _) => "v verify · j/k mismatches",
        };
        frame.render_widget(
            Line::from(format!(
                "{hints} │ 1-4 tab · r read again · ? help · q quit"
            ))
            .dim(),
            area,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use super::{Cursor, Progress, Setting, Step};
    use crate::tools::file_hash_recorder::archive::Extraction;
    use crate::tools::file_hash_recorder::config::{ArchivePolicy, OnError, Rehash, UpdateOptions};

    #[test]
    fn a_cursor_stays_on_the_list_and_keeps_its_line_shown() {
        let mut cursor = Cursor::default();
        cursor.move_by(-1, 30);
        assert_eq!(cursor.shown(10, 30), 0..10);
        cursor.move_by(12, 30);
        assert_eq!((cursor.line, cursor.shown(10, 30)), (12, 3..13));
        cursor.move_by(-4, 30);
        assert_eq!((cursor.line, cursor.shown(10, 30)), (8, 3..13));
        cursor.move_by(isize::MAX, 30);
        assert_eq!((cursor.line, cursor.shown(10, 30)), (29, 20..30));
        cursor.move_by(isize::MIN, 30);
        assert_eq!((cursor.line, cursor.shown(10, 30)), (0, 0..10));
        assert_eq!(cursor.shown(10, 4), 0..4);
        assert_eq!(cursor.shown(10, 0), 0..0);
    }

    #[test]
    fn scrolled_problems_stop_following_the_newest_until_scrolled_to_the_end() {
        let mut progress = Progress::default();
        progress.scroll(-1);
        assert!(progress.held);
        progress.scroll(isize::MAX);
        assert!(!progress.held);
    }

    #[test]
    fn each_update_option_steps_through_its_values_and_back() {
        let options = UpdateOptions {
            rehash: Rehash::Changed,
            archives: ArchivePolicy::Ignore,
            jobs: NonZeroUsize::MIN,
            on_error: OnError::Abort,
        };
        let values = |setting: Setting, step| {
            let mut options = options;
            let mut values = Vec::new();
            for _ in 0..3 {
                options = setting.changed(options, step);
                values.push(setting.value(&options));
            }
            values
        };
        assert_eq!(
            values(Setting::Rehash, Step::Next),
            [
                "every file",
                "the new files and the files whose size or mtime changed",
                "every file"
            ]
        );
        assert_eq!(
            values(Setting::Archives, Step::Next),
            [
                "recorded by extracting each archive to a temporary directory",
                "recorded by streaming each file out of its archive",
                "ignored"
            ]
        );
        assert_eq!(
            values(Setting::Archives, Step::Previous),
            [
                "recorded by streaming each file out of its archive",
                "recorded by extracting each archive to a temporary directory",
                "ignored"
            ]
        );
        assert_eq!(values(Setting::Jobs, Step::Next), ["2", "3", "4"]);
        assert_eq!(values(Setting::Jobs, Step::Previous), ["1", "1", "1"]);
        assert_eq!(
            values(Setting::OnError, Step::Previous),
            ["is skipped", "aborts the update", "is skipped"]
        );
        assert!(matches!(
            Setting::Archives.changed(options, Step::Next).archives,
            ArchivePolicy::Record(Extraction::TempDir)
        ));
    }
}
