use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph};

/// A single-line text input.
#[derive(Default)]
pub struct Field {
    text: String,
    /// Byte offset of the cursor, always on a char boundary.
    cursor: usize,
}

impl Field {
    pub const fn new(text: String) -> Self {
        let cursor = text.len();
        Self { text, cursor }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn handle(&mut self, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('a') if control => self.cursor = 0,
            KeyCode::Char('e') if control => self.cursor = self.text.len(),
            KeyCode::Char('u') if control => {
                self.text.drain(..self.cursor);
                self.cursor = 0;
            }
            KeyCode::Char('k') if control => self.text.truncate(self.cursor),
            KeyCode::Char('w') if control => {
                let before = self.text[..self.cursor].trim_end();
                let start = before
                    .char_indices()
                    .rfind(|(_, c)| c.is_whitespace())
                    .map_or(0, |(index, c)| index + c.len_utf8());
                self.text.drain(start..self.cursor);
                self.cursor = start;
            }
            KeyCode::Char(c) if !control && !key.modifiers.contains(KeyModifiers::ALT) => {
                self.text.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            KeyCode::Backspace => {
                if let Some((start, _)) = self.text[..self.cursor].char_indices().next_back() {
                    self.text.drain(start..self.cursor);
                    self.cursor = start;
                }
            }
            KeyCode::Delete => {
                if let Some(c) = self.text[self.cursor..].chars().next() {
                    self.text.drain(self.cursor..self.cursor + c.len_utf8());
                }
            }
            KeyCode::Left => {
                if let Some((start, _)) = self.text[..self.cursor].char_indices().next_back() {
                    self.cursor = start;
                }
            }
            KeyCode::Right => {
                if let Some(c) = self.text[self.cursor..].chars().next() {
                    self.cursor += c.len_utf8();
                }
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            _ => {}
        }
    }

    /// Draw in a box bordered in `border`. Returns where the terminal cursor belongs
    /// while this is the field being typed in.
    pub fn render(&self, frame: &mut Frame, area: Rect, title: &str, border: Color) -> Position {
        let block = Block::bordered()
            .title(format!(" {title} "))
            .border_style(Style::new().fg(border));
        let inner = block.inner(area);
        let before =
            u16::try_from(Line::raw(&self.text[..self.cursor]).width()).unwrap_or(u16::MAX);
        let scroll = before.saturating_sub(inner.width.saturating_sub(1));
        frame.render_widget(
            Paragraph::new(self.text.as_str())
                .scroll((0, scroll))
                .block(block),
            area,
        );
        Position::new(inner.x + (before - scroll), inner.y)
    }
}
