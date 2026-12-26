//! Only lead threads own tabs. Visiting one never reorders the strip.
#[derive(Default)]
pub(super) struct OpenTabs(Vec<u64>);

impl OpenTabs {
    pub fn ids(&self) -> &[u64] {
        &self.0
    }

    pub fn open(&mut self, lead: u64) {
        if !self.0.contains(&lead) {
            self.0.push(lead);
        }
    }

    pub fn retain(&mut self, exists: impl Fn(&u64) -> bool) {
        self.0.retain(exists);
    }

    pub fn close(&mut self, lead: u64, active: u64) -> Option<u64> {
        let Some(i) = self.0.iter().position(|&id| id == lead) else {
            return Some(active);
        };
        self.0.remove(i);
        if active == lead {
            self.0.get(i).or(self.0.last()).copied()
        } else {
            Some(active)
        }
    }

    pub fn cycle(&self, active: u64, forward: bool) -> Option<u64> {
        let len = self.0.len();
        if len < 2 {
            return None;
        }
        let i = self.0.iter().position(|&id| id == active)?;
        let delta = if forward { 1 } else { len - 1 };
        Some(self.0[(i + delta) % len])
    }
}
