//! Display names are local to a document. Session IDs carry permissions and authorship.
use std::collections::HashSet;

#[derive(Clone, PartialEq, Eq)]
pub struct Naming {
    pool: Vec<String>,
    pub(crate) allow_agent: bool,
}

impl Default for Naming {
    fn default() -> Self {
        Self::new("", true)
    }
}

impl Naming {
    pub fn new(names: &str, allow_agent: bool) -> Self {
        let mut seen = HashSet::new();
        let pool = names
            .split([',', '\n'])
            .filter_map(clean)
            .filter(|name| seen.insert(name.to_lowercase()))
            .collect();
        Self { pool, allow_agent }
    }

    pub fn examples(&self) -> String {
        let mut taken = Taken::default();
        ["Claude Code", "Claude Code", "Codex"]
            .map(|client| {
                let name = taken.pick(&self.pool, client);
                taken.add(&name);
                name
            })
            .join(", ")
    }

    pub(crate) fn pick(&self, identity: &Identity, taken: &Taken) -> String {
        match identity.explicit(self) {
            Some(name) => taken.pick(&[], name),
            None => taken.pick(&self.pool, &identity.client),
        }
    }
}

pub(crate) struct Identity {
    pub client: String,
    fixed: Option<String>,
    pub manual: Option<String>,
    pub chosen: Option<String>,
}

impl Identity {
    pub fn new(hello: &crate::wire::Hello) -> Self {
        Self {
            client: clean(hello.client.as_ref().unwrap_or(&hello.name))
                .unwrap_or_else(|| "Agent".into()),
            fixed: hello.client.as_ref().and_then(|_| clean(&hello.name)),
            manual: None,
            chosen: None,
        }
    }

    pub fn explicit(&self, naming: &Naming) -> Option<&str> {
        self.manual
            .as_deref()
            .or(self.fixed.as_deref())
            .or(self.chosen.as_deref().filter(|_| naming.allow_agent))
    }
}

pub(crate) fn clean(name: &str) -> Option<String> {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(48)
        .collect();
    // Ink calls the designer “You”, and agents see “the user”.
    match name.trim() {
        name if ["", "you", "the user"].contains(&name.to_lowercase().as_str()) => None,
        name => Some(name.into()),
    }
}

#[derive(Default)]
pub(crate) struct Taken {
    names: HashSet<String>,
    initials: HashSet<char>,
}

impl Taken {
    pub fn add(&mut self, name: &str) {
        let lower = name.to_lowercase();
        self.initials.extend(lower.chars().next());
        self.names.insert(lower);
    }

    fn pick(&self, pool: &[String], fallback: &str) -> String {
        let mut first_free = None;
        for name in pool {
            let lower = name.to_lowercase();
            if !self.names.contains(&lower) {
                if !lower.starts_with(|c| self.initials.contains(&c)) {
                    return name.clone();
                }
                first_free.get_or_insert(name);
            }
        }
        if let Some(name) = first_free {
            return name.clone();
        }
        let base = pool.first().map_or(fallback, String::as_str);
        let mut name = base.to_owned();
        let mut n = 1;
        while self.names.contains(&name.to_lowercase()) {
            n += 1;
            name = format!("{base} {n}");
        }
        name
    }
}
