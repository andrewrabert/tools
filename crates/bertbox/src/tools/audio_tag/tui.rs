use std::ops::ControlFlow;
use std::path::{self, Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Row, Table, TableState};

use crate::tools::audio_tag::audio_file::AudioFile;
use crate::tools::audio_tag::field::Field;
use crate::tools::audio_tag::tags::{Change, Tag, TagName, Tags, Values};

const TICK: Duration = Duration::from_millis(250);
const NOTICE_TIME: Duration = Duration::from_secs(3);
const QUIT_TIME: Duration = Duration::from_secs(3);
const PAGE: isize = 10;
/// Joins the values of a multi-valued tag while editing.
const SEPARATOR: &str = "; ";

/// A file with the tags it will have once saved.
struct Entry {
    file: AudioFile,
    /// Its path under the browsed directory.
    label: String,
    tags: Tags,
    modified: bool,
}

impl Entry {
    fn save(&mut self) -> Result<()> {
        self.file.retag(&self.tags)?;
        self.modified = false;
        Ok(())
    }
}

/// The pane that keys act on.
#[derive(Clone, Copy)]
enum Focus {
    Files,
    Tags,
}

/// A dialog over the panes that takes every key while open.
enum Modal {
    /// The values of a tag, joined on one line.
    Edit {
        name: TagName,
        original: Values,
        field: Field,
    },
    /// A new tag, its name being typed.
    AddName { name: Field, value: Field },
    /// A new tag, its value being typed.
    AddValue { name: Field, value: Field },
}

/// What a key leaves of a modal.
enum Answer {
    /// It stays open.
    Pending(Modal),
    Cancelled,
    Change(Change),
}

impl Modal {
    fn key(self, key: KeyEvent) -> Answer {
        match (self, key.code) {
            (_, KeyCode::Esc) => Answer::Cancelled,
            (
                Modal::Edit {
                    name,
                    original,
                    field,
                },
                KeyCode::Enter,
            ) => {
                if field.text() == original.join(SEPARATOR) {
                    Answer::Cancelled
                } else if original.len() > 1 {
                    let values: Vec<String> =
                        field.text().split(SEPARATOR).map(str::to_owned).collect();
                    Answer::Change(Change::Set {
                        name,
                        values: Values::from(values),
                    })
                } else {
                    Answer::Change(Change::Set {
                        name,
                        values: Values::from(vec![field.text().to_owned()]),
                    })
                }
            }
            (Modal::AddName { name, value }, KeyCode::Tab | KeyCode::BackTab | KeyCode::Enter) => {
                Answer::Pending(Modal::AddValue { name, value })
            }
            (Modal::AddValue { name, value }, KeyCode::Tab | KeyCode::BackTab) => {
                Answer::Pending(Modal::AddName { name, value })
            }
            (Modal::AddValue { name, value }, KeyCode::Enter) => {
                let name = TagName::new(name.text().trim());
                if name.as_str().is_empty() {
                    Answer::Cancelled
                } else {
                    Answer::Change(Change::Set {
                        name,
                        values: Values::from(vec![value.text().to_owned()]),
                    })
                }
            }
            (
                Modal::Edit {
                    name,
                    original,
                    mut field,
                },
                _,
            ) => {
                field.handle(key);
                Answer::Pending(Modal::Edit {
                    name,
                    original,
                    field,
                })
            }
            (Modal::AddName { mut name, value }, _) => {
                name.handle(key);
                Answer::Pending(Modal::AddName { name, value })
            }
            (Modal::AddValue { name, mut value }, _) => {
                value.handle(key);
                Answer::Pending(Modal::AddValue { name, value })
            }
        }
    }

    fn draw(&self, frame: &mut Frame) {
        let width = (frame.area().width * 4 / 5).min(60);
        let height = match self {
            Modal::Edit { .. } => 3,
            Modal::AddName { .. } | Modal::AddValue { .. } => 6,
        };
        let area = frame
            .area()
            .centered(Constraint::Length(width), Constraint::Length(height));
        frame.render_widget(Clear, area);
        match self {
            Modal::Edit { name, field, .. } => {
                let title = format!("Edit {}", name.as_str());
                let cursor = field.render(frame, area, &title, Color::Cyan);
                frame.set_cursor_position(cursor);
            }
            Modal::AddName { name, value } => {
                let [name_area, value_area] =
                    Layout::vertical([Constraint::Length(3), Constraint::Length(3)]).areas(area);
                let cursor = name.render(frame, name_area, "Tag name", Color::Cyan);
                value.render(frame, value_area, "Value", Color::DarkGray);
                frame.set_cursor_position(cursor);
            }
            Modal::AddValue { name, value } => {
                let [name_area, value_area] =
                    Layout::vertical([Constraint::Length(3), Constraint::Length(3)]).areas(area);
                name.render(frame, name_area, "Tag name", Color::DarkGray);
                let cursor = value.render(frame, value_area, "Value", Color::Cyan);
                frame.set_cursor_position(cursor);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Level {
    Info,
    Warning,
    Error,
}

/// A message shown in place of the key hints for a while.
struct Notice {
    text: String,
    level: Level,
    until: Instant,
}

impl Notice {
    fn new(text: String, level: Level) -> Self {
        Self {
            text,
            level,
            until: Instant::now() + NOTICE_TIME,
        }
    }
}

/// The interactive browser and editor of the tags of the files under a directory.
pub struct App {
    root: PathBuf,
    entries: Vec<Entry>,
    files: ListState,
    tags: TableState,
    focus: Focus,
    modal: Option<Modal>,
    notice: Option<Notice>,
    /// Until when a second quit discards unsaved changes.
    quit_armed: Option<Instant>,
}

impl App {
    /// Read the tags of the file at `path`, or of every audio file under it.
    pub fn open(path: &Path) -> Result<Self> {
        let path = path::absolute(path).with_context(|| format!("resolving {}", path.display()))?;
        let (root, files) = if path.is_file() {
            let root = path.parent().unwrap_or(&path).to_path_buf();
            (root, vec![AudioFile::at(path)])
        } else {
            let files = AudioFile::under(&path)?;
            (path, files)
        };
        if files.is_empty() {
            bail!("no audio files found in {}", root.display());
        }
        let entries = files
            .into_iter()
            .map(|file| {
                let tags = file.tags()?;
                let label = file
                    .path()
                    .strip_prefix(&root)
                    .unwrap_or(file.path())
                    .display()
                    .to_string();
                Ok(Entry {
                    file,
                    label,
                    tags,
                    modified: false,
                })
            })
            .collect::<Result<_>>()?;
        let mut app = Self {
            root,
            entries,
            files: ListState::default().with_selected(Some(0)),
            tags: TableState::default(),
            focus: Focus::Files,
            modal: None,
            notice: None,
            quit_armed: None,
        };
        app.reset_tag_selection();
        Ok(app)
    }

    /// Take over the terminal until quit.
    pub fn run(mut self) -> Result<()> {
        let mut terminal = ratatui::try_init().context("starting the terminal UI")?;
        let mut until_quit = || -> Result<()> {
            loop {
                terminal.draw(|frame| self.draw(frame))?;
                if event::poll(TICK)?
                    && let Event::Key(key) = event::read()?
                    && key.kind == KeyEventKind::Press
                    && self.key(key).is_break()
                {
                    return Ok(());
                }
                let now = Instant::now();
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.until <= now)
                {
                    self.notice = None;
                }
                if self.quit_armed.is_some_and(|until| until <= now) {
                    self.quit_armed = None;
                }
            }
        };
        let result = until_quit();
        ratatui::restore();
        result
    }

    /// Act on a key; breaks when it quits.
    fn key(&mut self, key: KeyEvent) -> ControlFlow<()> {
        if let Some(modal) = self.modal.take() {
            match modal.key(key) {
                Answer::Pending(modal) => self.modal = Some(modal),
                Answer::Cancelled => {}
                Answer::Change(change) => self.change(change),
            }
            return ControlFlow::Continue(());
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char(c) if c == 'q' || (c == 'c' && control) => {
                let unsaved = self.entries.iter().filter(|entry| entry.modified).count();
                if unsaved == 0 || self.quit_armed.is_some() {
                    return ControlFlow::Break(());
                }
                self.quit_armed = Some(Instant::now() + QUIT_TIME);
                self.notice = Some(Notice::new(
                    format!("{unsaved} unsaved file(s). Press q again to discard."),
                    Level::Warning,
                ));
            }
            KeyCode::Char('a') => {
                if self.selected().is_some() {
                    self.modal = Some(Modal::AddName {
                        name: Field::default(),
                        value: Field::default(),
                    });
                }
            }
            KeyCode::Char('x') | KeyCode::Delete => {
                if let Some(tag) = self.selected_tag() {
                    self.change(Change::Delete {
                        name: tag.name.clone(),
                    });
                }
            }
            KeyCode::Char('s') => {
                if let Some(entry) = self
                    .files
                    .selected()
                    .and_then(|index| self.entries.get_mut(index))
                    && entry.modified
                {
                    self.notice = Some(match entry.save() {
                        Ok(()) => {
                            let name = entry.file.path().file_name().map_or_else(
                                || entry.label.clone(),
                                |name| name.to_string_lossy().into_owned(),
                            );
                            Notice::new(format!("Saved {name}"), Level::Info)
                        }
                        Err(error) => Notice::new(format!("{error:#}"), Level::Error),
                    });
                }
            }
            KeyCode::Char('S') => {
                let mut saved = 0;
                let mut failure = None;
                for entry in self.entries.iter_mut().filter(|entry| entry.modified) {
                    match entry.save() {
                        Ok(()) => saved += 1,
                        Err(error) => {
                            failure.get_or_insert(error);
                        }
                    }
                }
                self.notice = Some(match failure {
                    Some(error) => Notice::new(format!("{error:#}"), Level::Error),
                    None => {
                        let plural = if saved == 1 { "" } else { "s" };
                        Notice::new(format!("Saved {saved} file{plural}"), Level::Info)
                    }
                });
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::Files => Focus::Tags,
                    Focus::Tags => Focus::Files,
                };
            }
            KeyCode::Left | KeyCode::Char('h') => self.focus = Focus::Files,
            KeyCode::Right | KeyCode::Char('l') => self.focus = Focus::Tags,
            KeyCode::Enter => match self.focus {
                Focus::Files => self.focus = Focus::Tags,
                Focus::Tags => {
                    self.modal = self.selected_tag().map(|tag| Modal::Edit {
                        name: tag.name.clone(),
                        original: tag.values.clone(),
                        field: Field::new(tag.values.join(SEPARATOR)),
                    });
                }
            },
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::PageUp => self.move_by(-PAGE),
            KeyCode::PageDown => self.move_by(PAGE),
            KeyCode::Home | KeyCode::Char('g') => self.move_by(isize::MIN),
            KeyCode::End | KeyCode::Char('G') => self.move_by(isize::MAX),
            _ => {}
        }
        ControlFlow::Continue(())
    }

    /// Change a tag of the selected file, leaving it modified.
    fn change(&mut self, change: Change) {
        let Some(entry) = self
            .files
            .selected()
            .and_then(|index| self.entries.get_mut(index))
        else {
            return;
        };
        match change {
            Change::Set { name, values } => entry.tags.set(name, values),
            Change::Delete { name } => entry.tags.remove(&name),
        }
        entry.modified = true;
        let count = entry.tags.iter().len();
        self.tags.select(match self.tags.selected() {
            _ if count == 0 => None,
            Some(index) => Some(index.min(count - 1)),
            None => Some(0),
        });
    }

    fn selected(&self) -> Option<&Entry> {
        self.files
            .selected()
            .and_then(|index| self.entries.get(index))
    }

    fn selected_tag(&self) -> Option<Tag<'_>> {
        let entry = self.selected()?;
        entry.tags.iter().nth(self.tags.selected()?)
    }

    /// Move the focused pane's selection, clamped to its rows.
    fn move_by(&mut self, delta: isize) {
        let (selected, count) = match self.focus {
            Focus::Files => (self.files.selected(), self.entries.len()),
            Focus::Tags => (
                self.tags.selected(),
                self.selected().map_or(0, |entry| entry.tags.iter().len()),
            ),
        };
        if count == 0 {
            return;
        }
        let current = selected.unwrap_or(0).cast_signed();
        let target = current
            .saturating_add(delta)
            .clamp(0, (count - 1).cast_signed());
        let target = Some(target.cast_unsigned());
        match self.focus {
            Focus::Files => {
                if target != selected {
                    self.files.select(target);
                    self.reset_tag_selection();
                }
            }
            Focus::Tags => self.tags.select(target),
        }
    }

    /// Select the first tag of the selected file.
    fn reset_tag_selection(&mut self) {
        let first = self
            .selected()
            .and_then(|entry| entry.tags.iter().next())
            .map(|_| 0);
        *self.tags.offset_mut() = 0;
        self.tags.select(first);
    }

    fn draw(&mut self, frame: &mut Frame) {
        let [header, body, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let [files, tags] =
            Layout::horizontal([Constraint::Fill(2), Constraint::Fill(3)]).areas(body);
        let focused = (Color::Cyan, Style::new().reversed());
        let unfocused = (Color::DarkGray, Style::new().bg(Color::DarkGray));
        let ((files_border, files_highlight), (tags_border, tags_highlight)) = match self.focus {
            Focus::Files => (focused, unfocused),
            Focus::Tags => (unfocused, focused),
        };

        frame.render_widget(
            Line::from(vec![
                " audio-tag ".bold().reversed(),
                " ".into(),
                self.root.display().to_string().dim(),
            ]),
            header,
        );

        let items: Vec<ListItem> = self
            .entries
            .iter()
            .map(|entry| {
                let marker = if entry.modified { "* " } else { "  " };
                ListItem::new(format!("{marker}{}", entry.label))
            })
            .collect();
        let list = List::new(items)
            .block(
                Block::bordered()
                    .title(" Files ")
                    .border_style(Style::new().fg(files_border)),
            )
            .highlight_style(files_highlight);
        frame.render_stateful_widget(list, files, &mut self.files);

        let tags_block = Block::bordered()
            .title(" Tags ")
            .border_style(Style::new().fg(tags_border));
        match self
            .files
            .selected()
            .and_then(|index| self.entries.get(index))
        {
            None => frame.render_widget(tags_block, tags),
            Some(entry) => {
                let name_width = entry
                    .tags
                    .iter()
                    .map(|tag| Line::raw(tag.name.as_str()).width())
                    .max()
                    .unwrap_or(0)
                    .max(3);
                let rows = entry.tags.iter().map(|tag| {
                    Row::new([tag.name.as_str().to_owned(), tag.values.join(SEPARATOR)])
                });
                let table = Table::new(
                    rows,
                    [
                        Constraint::Length(u16::try_from(name_width).unwrap_or(u16::MAX)),
                        Constraint::Fill(1),
                    ],
                )
                .header(Row::new(["Tag", "Value"]).bold())
                .column_spacing(2)
                .block(tags_block)
                .row_highlight_style(tags_highlight);
                frame.render_stateful_widget(table, tags, &mut self.tags);
            }
        }

        let hints = match &self.notice {
            Some(notice) => {
                let color = match notice.level {
                    Level::Info => Color::Green,
                    Level::Warning => Color::Yellow,
                    Level::Error => Color::Red,
                };
                Line::from(format!(" {}", notice.text)).fg(color)
            }
            None => {
                let keys: &[(&str, &str)] = match self.modal {
                    Some(Modal::Edit { .. }) => &[("enter", "Save"), ("esc", "Cancel")],
                    Some(Modal::AddName { .. } | Modal::AddValue { .. }) => {
                        &[("enter", "Next/Add"), ("tab", "Switch"), ("esc", "Cancel")]
                    }
                    None => &[
                        ("q", "Quit"),
                        ("a", "Add"),
                        ("x", "Delete"),
                        ("s", "Save"),
                        ("S", "Save All"),
                        ("enter", "Edit"),
                        ("tab", "Pane"),
                    ],
                };
                let mut spans = Vec::new();
                for (key, label) in keys {
                    spans.push(Span::from(format!(" {key} ")).bold().reversed());
                    spans.push(Span::from(format!(" {label}  ")));
                }
                Line::from(spans)
            }
        };
        frame.render_widget(hints, footer);
        if let Some(modal) = &self.modal {
            modal.draw(frame);
        }
    }
}
