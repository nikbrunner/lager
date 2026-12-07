use std::ops::Deref;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Style;
use ratatui::text::Span;

use crate::presentation::escape;

/// A single-line text field and the cursor inside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct TextInput {
    text: String,
    /// A byte offset on a character boundary of `text`.
    cursor: usize,
}

impl Deref for TextInput {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

impl From<String> for TextInput {
    fn from(text: String) -> Self {
        Self {
            cursor: text.len(),
            text,
        }
    }
}

impl TextInput {
    pub(super) fn as_str(&self) -> &str {
        &self.text
    }

    pub(super) fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Applies one editing key at the cursor; keys that edit nothing leave the field as it is.
    pub(super) fn edit(&mut self, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Left if control || alt => self.cursor = self.word_start(),
            KeyCode::Right if control || alt => self.cursor = self.word_end(),
            KeyCode::Left => self.cursor = self.previous(),
            KeyCode::Right => self.cursor = self.next(),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Char('a') if control => self.cursor = 0,
            KeyCode::Char('e') if control => self.cursor = self.text.len(),
            KeyCode::Char('b') if alt => self.cursor = self.word_start(),
            KeyCode::Char('f') if alt => self.cursor = self.word_end(),
            KeyCode::Char('u') if control => self.remove(0, self.cursor),
            KeyCode::Char('w') if control => self.remove(self.word_start(), self.cursor),
            KeyCode::Backspace if alt || control => self.remove(self.word_start(), self.cursor),
            KeyCode::Backspace => self.remove(self.previous(), self.cursor),
            KeyCode::Delete => self.remove(self.cursor, self.next()),
            KeyCode::Char(character)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                self.text.insert(self.cursor, character);
                self.cursor += character.len_utf8();
            }
            _ => {}
        }
    }

    /// The escaped text with the cursor drawn in `cursor` over the character it stands on, or as
    /// a block after the last one.
    pub(super) fn spans(&self, cursor: Style) -> Vec<Span<'static>> {
        let (before, after) = self.text.split_at(self.cursor);
        let mut spans = vec![Span::raw(escape(before))];
        let mut rest = after.chars();
        match rest.next() {
            Some(under) => {
                spans.push(Span::styled(escape(under), cursor));
                spans.push(Span::raw(escape(rest.as_str())));
            }
            None => spans.push(Span::raw("█")),
        }
        spans
    }

    /// `spans` on one line of `width` columns: text cut before the cursor keeps its end after
    /// `…`, text cut after it ends in `…`.
    pub(super) fn spans_within(&self, cursor: Style, width: usize) -> Vec<Span<'static>> {
        let (before, after) = self.text.split_at(self.cursor);
        let mut rest = after.chars();
        let under = match rest.next() {
            Some(under) => Span::styled(escape(under), cursor),
            None => Span::raw("█"),
        };
        let before = super::abbreviate(&escape(before), width.saturating_sub(under.width()), true);
        let room = width.saturating_sub(Span::raw(before.as_str()).width() + under.width());
        let after = super::abbreviate(&escape(rest.as_str()), room, false);
        vec![Span::raw(before), under, Span::raw(after)]
    }

    fn remove(&mut self, from: usize, to: usize) {
        self.text.replace_range(from..to, "");
        self.cursor = from;
    }

    fn previous(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next(&self) -> usize {
        self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |character| self.cursor + character.len_utf8())
    }

    /// The start of the word before the cursor; a word is a run of letters and digits.
    fn word_start(&self) -> usize {
        let mut start = self.cursor;
        let mut in_word = false;
        for (index, character) in self.text[..self.cursor].char_indices().rev() {
            if character.is_alphanumeric() {
                in_word = true;
            } else if in_word {
                break;
            }
            start = index;
        }
        start
    }

    /// The end of the word after the cursor.
    fn word_end(&self) -> usize {
        let mut end = self.cursor;
        let mut in_word = false;
        for (index, character) in self.text[self.cursor..].char_indices() {
            if character.is_alphanumeric() {
                in_word = true;
            } else if in_word {
                break;
            }
            end = self.cursor + index + character.len_utf8();
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(input: &mut TextInput, code: KeyCode, modifiers: KeyModifiers) {
        input.edit(KeyEvent::new(code, modifiers));
    }

    fn typed(input: &mut TextInput, text: &str) {
        for character in text.chars() {
            press(input, KeyCode::Char(character), KeyModifiers::NONE);
        }
    }

    #[test]
    fn typing_inserts_at_the_cursor_and_keeps_non_ascii_whole() {
        let mut input = TextInput::default();
        typed(&mut input, "äöü");
        press(&mut input, KeyCode::Left, KeyModifiers::NONE);
        typed(&mut input, "ß");
        assert_eq!(input.as_str(), "äößü");
        press(&mut input, KeyCode::Delete, KeyModifiers::NONE);
        press(&mut input, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(input.as_str(), "äö");
        press(&mut input, KeyCode::Right, KeyModifiers::NONE);
        press(&mut input, KeyCode::Right, KeyModifiers::NONE);
        press(&mut input, KeyCode::Delete, KeyModifiers::NONE);
        assert_eq!(input.as_str(), "äö");
    }

    #[test]
    fn home_end_and_the_readline_pair_move_to_the_ends() {
        let mut input = TextInput::from("abc".to_owned());
        press(&mut input, KeyCode::Home, KeyModifiers::NONE);
        typed(&mut input, "1");
        press(&mut input, KeyCode::End, KeyModifiers::NONE);
        typed(&mut input, "2");
        press(&mut input, KeyCode::Char('a'), KeyModifiers::CONTROL);
        typed(&mut input, "3");
        press(&mut input, KeyCode::Char('e'), KeyModifiers::CONTROL);
        typed(&mut input, "4");
        assert_eq!(input.as_str(), "31abc24");
    }

    #[test]
    fn words_jump_and_delete_by_letters_and_digits() {
        let mut input = TextInput::from("org/my-repo 2".to_owned());
        press(&mut input, KeyCode::Left, KeyModifiers::ALT);
        press(&mut input, KeyCode::Char('b'), KeyModifiers::ALT);
        typed(&mut input, "|");
        assert_eq!(input.as_str(), "org/my-|repo 2");
        press(&mut input, KeyCode::Char('f'), KeyModifiers::ALT);
        press(&mut input, KeyCode::Right, KeyModifiers::ALT);
        typed(&mut input, "|");
        assert_eq!(input.as_str(), "org/my-|repo 2|");
        press(&mut input, KeyCode::Backspace, KeyModifiers::ALT);
        assert_eq!(input.as_str(), "org/my-|repo ");
        press(&mut input, KeyCode::Char('w'), KeyModifiers::CONTROL);
        assert_eq!(input.as_str(), "org/my-|");
        press(&mut input, KeyCode::Char('w'), KeyModifiers::CONTROL);
        assert_eq!(input.as_str(), "org/");
    }

    #[test]
    fn ctrl_u_deletes_from_the_start_to_the_cursor() {
        let mut input = TextInput::from("abcdef".to_owned());
        press(&mut input, KeyCode::Left, KeyModifiers::NONE);
        press(&mut input, KeyCode::Left, KeyModifiers::NONE);
        press(&mut input, KeyCode::Char('u'), KeyModifiers::CONTROL);
        assert_eq!(input.as_str(), "ef");
        typed(&mut input, "x");
        assert_eq!(input.as_str(), "xef");
    }

    #[test]
    fn editing_at_the_edges_changes_nothing() {
        let mut input = TextInput::default();
        for code in [
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Left,
            KeyCode::Right,
        ] {
            press(&mut input, code, KeyModifiers::NONE);
        }
        press(&mut input, KeyCode::Char('w'), KeyModifiers::CONTROL);
        press(&mut input, KeyCode::Char('u'), KeyModifiers::CONTROL);
        assert_eq!(input.as_str(), "");
    }

    #[test]
    fn the_cursor_marks_the_character_it_stands_on() {
        let reversed = Style::default().add_modifier(ratatui::style::Modifier::REVERSED);
        let mut input = TextInput::from("a\tb".to_owned());
        let at_end = input.spans(reversed);
        assert_eq!(
            at_end
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>(),
            "a\\tb█"
        );
        press(&mut input, KeyCode::Left, KeyModifiers::NONE);
        press(&mut input, KeyCode::Left, KeyModifiers::NONE);
        let inside = input.spans(reversed);
        assert_eq!(inside[1].content, "\\t");
        assert_eq!(inside[1].style, reversed);
    }
}
