//! The host revalidates identifiers when following a history entry.
const LIMIT: usize = 32;

/// An entry ID, view settings and page or offset. Never cache record contents.
pub type Visit<Id, Settings> = (Id, Settings, usize);

/// Bounded navigation for private and server graphs.
#[derive(Debug)]
pub struct GraphHistory<Id, Settings> {
    back: Vec<Visit<Id, Settings>>,
    forward: Vec<Visit<Id, Settings>>,
}

impl<Id, Settings> Default for GraphHistory<Id, Settings> {
    fn default() -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
        }
    }
}

impl<Id: PartialEq, Settings: PartialEq> GraphHistory<Id, Settings> {
    fn push(stack: &mut Vec<Visit<Id, Settings>>, visit: Visit<Id, Settings>) {
        if stack.len() == LIMIT {
            stack.remove(0);
        }
        stack.push(visit);
    }

    /// A fresh selection clears the forward branch unless it is a no-op.
    pub fn visit(&mut self, current: Visit<Id, Settings>, target: &Visit<Id, Settings>) {
        if current != *target {
            Self::push(&mut self.back, current);
            self.forward.clear();
        }
    }

    /// Whether to show the given direction in the navigation bar.
    pub fn available(&self, forward: bool) -> bool {
        if forward {
            !self.forward.is_empty()
        } else {
            !self.back.is_empty()
        }
    }

    /// Drop links revoked by a host refresh.
    pub fn retain(&mut self, valid: impl Fn(&Id) -> bool) {
        self.back.retain(|visit| valid(&visit.0));
        self.forward.retain(|visit| valid(&visit.0));
    }

    /// Resolve through the active authorised IDs, skipping duplicate or stale steps.
    pub fn step(
        &mut self,
        current: Visit<Id, Settings>,
        forward: bool,
        valid: impl Fn(&Id) -> bool,
    ) -> Option<Visit<Id, Settings>> {
        let (past, future) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        while let Some(target) = past.pop() {
            if target != current && valid(&target.0) {
                Self::push(future, current);
                return Some(target);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visits_are_bounded_in_both_directions_and_rechecked() {
        let mut history = GraphHistory::default();
        let entry = |i| (i, (), 0);
        for i in 0..40 {
            history.visit(entry(i), &entry(i + 1));
        }
        let mut current = entry(40);
        for i in (8..40).rev() {
            current = history.step(current, false, |_| true).expect("back");
            assert_eq!(current, entry(i));
        }
        assert!(!history.available(false));
        history.retain(|i| *i != 9);
        assert_eq!(history.step(current, true, |i| *i != 10), Some(entry(11)));
        history.visit(entry(11), &entry(11));
        assert!(history.available(true));
        history.visit(entry(11), &entry(60));
        assert!(!history.available(true));
    }
}
