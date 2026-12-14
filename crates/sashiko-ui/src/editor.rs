//! Multiline UTF-8 editing with grapheme-aligned selection and IME composition.
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Default)]
pub struct TextEditor {
    text: String,
    anchor: usize,
    caret: usize,
    preedit: String,
    preedit_selection: Option<(usize, usize)>,
}

impl TextEditor {
    /// Stage an edit and its dependent resources. A rejected edit leaves the
    /// current text, selection and composition intact and returns the caller's error.
    pub fn prepare_edit<T, E>(
        &self,
        change: impl FnOnce(&mut Self),
        prepare: impl FnOnce(&Self) -> Result<T, E>,
    ) -> Result<(Self, T), E> {
        let mut candidate = self.clone();
        change(&mut candidate);
        let resources = prepare(&candidate)?;
        Ok((candidate, resources))
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn caret(&self) -> usize {
        self.caret
    }
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }
    pub fn composing(&self) -> bool {
        !self.preedit.is_empty()
    }

    /// An index obtained by shaped text hit testing can fall inside a cluster.
    pub fn place(&mut self, byte: usize, extend: bool) {
        if self.composing() {
            return;
        }
        self.caret = self
            .text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .find(|&i| i >= byte)
            .unwrap_or(self.text.len());
        if !extend {
            self.anchor = self.caret;
        }
    }
    pub fn select_all(&mut self) {
        self.preedit.clear();
        self.anchor = 0;
        self.caret = self.text.len();
    }
    pub fn move_grapheme(&mut self, forward: bool, extend: bool) {
        self.preedit.clear();
        let range = self.selection();
        self.caret = if !extend && !range.is_empty() {
            if forward { range.end } else { range.start }
        } else if forward {
            self.text[self.caret..]
                .graphemes(true)
                .next()
                .map_or(self.caret, |g| self.caret + g.len())
        } else {
            self.text[..self.caret]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        if !extend {
            self.anchor = self.caret;
        }
    }
    /// Replace the selection, including committed IME output or pasted lines.
    pub fn insert(&mut self, content: &str) {
        let range = self.selection();
        let end = range.start + content.len();
        self.text.replace_range(range, content);
        // Combining characters and joiners can merge clusters across an edit.
        self.caret = self
            .text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .find(|&i| i >= end)
            .unwrap_or(self.text.len());
        self.anchor = self.caret;
        self.preedit.clear();
    }
    pub fn delete(&mut self, forward: bool) {
        if self.selection().is_empty() {
            self.move_grapheme(forward, true);
        }
        self.insert("");
    }
    pub fn set_preedit(&mut self, value: &str) {
        self.compose(value, Some((value.len(), value.len())));
    }

    pub fn compose(&mut self, value: &str, selection: Option<(usize, usize)>) {
        self.preedit.clear();
        self.preedit.push_str(value);
        self.preedit_selection =
            selection.filter(|&(a, b)| value.is_char_boundary(a) && value.is_char_boundary(b));
    }

    pub fn display_selection(&self) -> (usize, usize) {
        if self.preedit.is_empty() {
            return (self.anchor, self.caret);
        }
        let start = self.selection().start;
        let (a, b) = self
            .preedit_selection
            .unwrap_or((self.preedit.len(), self.preedit.len()));
        (start + a, start + b)
    }
    /// Borrowed runs for shaping the current composition at the selection.
    pub fn display_parts(&self) -> [&str; 3] {
        let selection = self.selection();
        if self.preedit.is_empty() {
            return [&self.text[..self.caret], "", &self.text[self.caret..]];
        }
        [
            &self.text[..selection.start],
            &self.preedit,
            &self.text[selection.end..],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ime_replaces_a_selected_grapheme_only_on_commit() {
        let mut edit = TextEditor::default();
        edit.insert("A\n👩‍🚀");
        edit.move_grapheme(false, true);
        assert_eq!(edit.selected(), "👩‍🚀");
        edit.set_preedit("かな");
        assert_eq!(edit.display_parts(), ["A\n", "かな", ""]);
        assert_eq!(edit.text(), "A\n👩‍🚀");
        edit.insert("仮名");
        edit.delete(false);
        assert_eq!(edit.text(), "A\n仮");
    }
}
