/// Part of a text that differs from an older text.
#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub(crate) start: usize,
    pub(crate) old_end: usize,
    pub(crate) new_end: usize,
}

impl Change {
    /// Finds the shortest range outside which both texts are the same.
    #[must_use]
    pub fn new(old: &str, new: &str) -> Self {
        let start = old
            .bytes()
            .zip(new.bytes())
            .take_while(|(left, right)| left == right)
            .count();

        let end = old.as_bytes()[start..]
            .iter()
            .rev()
            .zip(new.as_bytes()[start..].iter().rev())
            .take_while(|(left, right)| left == right)
            .count();

        Self {
            start,
            old_end: old.len() - end,
            new_end: new.len() - end,
        }
    }

    /// Returns the offset at which both texts start to differ.
    #[must_use]
    pub fn start(self) -> usize {
        self.start
    }

    /// Returns where an offset in the new text was, unless it is at the change.
    #[must_use]
    pub fn before(self, offset: usize) -> Option<usize> {
        if offset < self.start {
            Some(offset)
        } else if offset > self.new_end {
            Some(offset - self.new_end + self.old_end)
        } else {
            None
        }
    }

    /// Returns where an offset in the old text is now, unless it was at the change.
    #[must_use]
    pub fn after(self, offset: usize) -> Option<usize> {
        if offset < self.start {
            Some(offset)
        } else if offset > self.old_end {
            Some(offset - self.old_end + self.new_end)
        } else {
            None
        }
    }
}
