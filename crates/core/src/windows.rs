//! Which menu windows are open, in the order they were opened, judging only by which ones run.

#[derive(Debug, Default)]
pub struct Windows {
    /// Counts frames. Each window runs once per frame, so a new one starts when one runs again.
    frame: u64,
    /// Each open window, and the frame it last ran in.
    open: Vec<(u64, u64)>,
}

impl Windows {
    pub const fn new() -> Self {
        Self {
            frame: 0,
            open: Vec::new(),
        }
    }

    /// Has to be called each time a window has run. Returns whether it is new.
    pub fn ran(&mut self, id: u64, still_open: bool) -> bool {
        if !still_open {
            self.open.retain(|w| w.0 != id);
            return false;
        }
        let Some(i) = self.open.iter().position(|w| w.0 == id) else {
            self.open.push((id, self.frame));
            return true;
        };
        if self.open[i].1 < self.frame {
            self.open[i].1 = self.frame;
        } else {
            // Forget those that did not run in the frame that ends here.
            let ended = self.frame;
            self.frame += 1;
            self.open[i].1 = self.frame;
            self.open.retain(|w| w.1 >= ended);
        }
        false
    }

    pub fn newest(&self) -> Option<u64> {
        self.open.last().map(|w| w.0)
    }

    pub fn contains(&self, id: u64) -> bool {
        self.open.iter().any(|w| w.0 == id)
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_newest_window() {
        let mut w = Windows::new();
        let mut frame = |ids: &[u64]| {
            let new = ids.iter().filter(|id| w.ran(**id, true)).count();
            (new, w.newest())
        };
        assert_eq!(frame(&[1, 2]), (2, Some(2)));
        assert_eq!(frame(&[1, 2]), (0, Some(2)));
        assert_eq!(frame(&[3, 1, 2]), (1, Some(3)), "order of opening, not of running");
        frame(&[1, 2]);
        assert_eq!(frame(&[1, 2]), (0, Some(2)), "3 stopped running");
        assert!(!w.ran(2, false));
        assert_eq!((w.newest(), w.contains(2)), (Some(1), false));
        assert!(w.ran(2, true), "opened again");
    }
}
