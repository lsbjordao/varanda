//! Undo and redo, which GTK 3 text views lack.
const MAX_GROUPS: usize = 2000;

#[derive(Clone, PartialEq, Debug)]
pub struct Edit {
    pub at: i32,
    pub text: String,
    pub insert: bool,
}

impl Edit {
    fn len(&self) -> i32 {
        self.text.chars().count() as i32
    }
    fn inverse(&self) -> Self {
        Self {
            insert: !self.insert,
            ..self.clone()
        }
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Vec<Edit>>,
    redo: Vec<Vec<Edit>>,
    /// Edits of the action in progress, undone together.
    group: Vec<Edit>,
    depth: usize,
    /// Undo steps that lead to the text on disk.
    saved: Option<usize>,
    /// The next edit starts a step of its own.
    sealed: bool,
}

impl History {
    pub fn begin(&mut self) {
        self.depth += 1;
    }

    pub fn end(&mut self) {
        self.depth = self.depth.saturating_sub(1);
        if self.depth == 0 {
            self.commit();
        }
    }

    pub fn record(&mut self, edit: Edit) {
        self.group.push(edit);
        if self.depth == 0 {
            self.commit();
        }
    }

    fn commit(&mut self) {
        let group = std::mem::take(&mut self.group);
        if group.is_empty() {
            return;
        }
        self.redo.clear();
        if self.saved.is_some_and(|n| n > self.undo.len()) {
            self.saved = None;
        }
        if !self.sealed {
            if let ([new], Some([last])) = (&group[..], self.undo.last_mut().map(|g| &mut g[..])) {
                if join(last, new) {
                    return;
                }
            }
        }
        self.sealed = false;
        self.undo.push(group);
        if self.undo.len() > MAX_GROUPS {
            self.undo.remove(0);
            self.saved = self.saved.and_then(|n| n.checked_sub(1));
        }
    }

    /// Edits to apply in order.
    pub fn undo(&mut self) -> Vec<Edit> {
        let Some(group) = self.undo.pop() else {
            return vec![];
        };
        self.sealed = true;
        let edits = group.iter().rev().map(Edit::inverse).collect();
        self.redo.push(group);
        edits
    }

    pub fn redo(&mut self) -> Vec<Edit> {
        let Some(group) = self.redo.pop() else {
            return vec![];
        };
        self.sealed = true;
        self.undo.push(group.clone());
        group
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
        self.sealed = true;
    }

    pub fn is_saved(&self) -> bool {
        self.saved == Some(self.undo.len())
    }

    /// The file is gone, so no step matches it any more.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    /// The text was replaced from disk.
    pub fn reset(&mut self) {
        *self = Self::default();
        self.mark_saved();
    }
}

/// Typing a word, or holding Backspace, is one step.
fn join(last: &mut Edit, new: &Edit) -> bool {
    if new.len() != 1 || last.insert != new.insert || new.text == "\n" {
        return false;
    }
    if new.insert {
        let word =
            last.text.ends_with(char::is_whitespace) && !new.text.starts_with(char::is_whitespace);
        if last.at + last.len() != new.at || word || last.text.contains('\n') {
            return false;
        }
        last.text.push_str(&new.text);
    } else {
        if new.at + 1 != last.at || last.text.starts_with('\n') {
            return false;
        }
        last.at = new.at;
        last.text.insert_str(0, &new.text);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &mut Vec<char>, edits: &[Edit]) {
        for e in edits {
            let at = e.at as usize;
            if e.insert {
                text.splice(at..at, e.text.chars());
            } else {
                let gone: String = text.drain(at..at + e.len() as usize).collect();
                assert_eq!(gone, e.text);
            }
        }
    }

    #[test]
    fn undoes_words_and_knows_the_saved_text() {
        let (mut h, mut text) = (History::default(), vec![]);
        h.reset();
        for (i, c) in "olá mundo".chars().enumerate() {
            let e = Edit {
                at: i as i32,
                text: c.into(),
                insert: true,
            };
            apply(&mut text, std::slice::from_ref(&e));
            h.record(e);
        }
        assert!(!h.is_saved());
        let undo = h.undo();
        apply(&mut text, &undo);
        assert_eq!(text.iter().collect::<String>(), "olá ");
        h.mark_saved();
        let undo = h.undo();
        apply(&mut text, &undo);
        assert!(text.is_empty() && !h.is_saved() && h.undo().is_empty());
        let redo = h.redo();
        apply(&mut text, &redo);
        assert!(h.is_saved());
        // A new edit after going back past the saved text drops it.
        h.undo();
        h.record(Edit {
            at: 0,
            text: "x".into(),
            insert: true,
        });
        assert!(!h.is_saved() && h.redo().is_empty());
    }

    #[test]
    fn groups_and_backspace_are_single_steps() {
        let edit = |at, text: &str, insert| Edit {
            at,
            text: text.into(),
            insert,
        };
        let mut text: Vec<char> = "abcd".chars().collect();
        let mut h = History::default();
        for e in [edit(3, "d", false), edit(2, "c", false)] {
            apply(&mut text, std::slice::from_ref(&e));
            h.record(e);
        }
        h.begin();
        for e in [edit(0, "ab", false), edit(0, "é\n", true)] {
            apply(&mut text, std::slice::from_ref(&e));
            h.record(e);
        }
        h.end();
        let undo = h.undo();
        apply(&mut text, &undo);
        assert_eq!(text, ['a', 'b']);
        let undo = h.undo();
        apply(&mut text, &undo);
        assert_eq!(text, ['a', 'b', 'c', 'd']);
    }
}
