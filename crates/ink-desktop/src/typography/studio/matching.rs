use ink_scene::text::{FaceMetrics, Family, Fonts};
use std::cmp::Reverse;

pub fn with_family(list: &str, family: &str) -> String {
    let rest = ink_model::families(list)
        .skip(1)
        .filter(|other| *other != family);
    std::iter::once(family)
        .chain(rest)
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Heading,
    Body,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub attached: bool,
    pub class: &'static str,
    pub mood: &'static str,
    metrics: FaceMetrics,
    bold: bool,
    regular: bool,
    search: String,
}

fn tags(name: &str, metrics: FaceMetrics) -> (&'static str, &'static str) {
    match name {
        "georgia" | "baskerville" | "libre baskerville" | "garamond" | "times new roman"
        | "merriweather" | "cambria" | "palatino linotype" | "source serif 4" => {
            ("Serif", "classic")
        }
        "playfair display" | "bodoni mt" | "didot" => ("Serif", "elegant"),
        "verdana" | "tahoma" | "segoe ui" | "open sans" | "source sans 3" => ("Sans", "readable"),
        "inter" | "arial" | "helvetica" | "roboto" | "aptos" | "sf pro" => ("Sans", "modern"),
        "nunito" | "quicksand" | "calibri" | "trebuchet ms" | "comic sans ms" => {
            ("Sans", "friendly")
        }
        "impact" | "anton" | "bebas neue" | "arial black" => ("Sans", "bold"),
        _ if metrics.monospace || name.contains("mono") => ("Mono", "technical"),
        _ if name.contains("script") || name.contains("handwriting") => ("Script", "expressive"),
        _ if name.contains("sans") || metrics.serif == Some(false) => ("Sans", "modern"),
        _ if name.contains("serif") || metrics.serif == Some(true) => ("Serif", "classic"),
        _ if metrics.x_height.is_some_and(|x| x >= 0.5) => ("Text", "tall lowercase"),
        _ => ("Text", "local"),
    }
}

impl Profile {
    pub fn new(family: &Family, metrics: FaceMetrics) -> Self {
        let name = family.name.to_lowercase();
        let (class, mood) = tags(&name, metrics);
        let supports = |weight| {
            family
                .faces
                .iter()
                .any(|f| !f.italic && (f.variable || f.weight == weight))
        };
        let bold = supports(700);
        let regular = supports(400);
        let mut search = format!("{name} {} {mood}", class.to_lowercase());
        if bold {
            search.push_str(" bold heading");
        }
        if regular {
            search.push_str(" regular body");
        }
        if family.attached {
            search.push_str(" attached");
        }
        Self {
            name: family.name.clone(),
            attached: family.attached,
            class,
            mood,
            metrics,
            bold,
            regular,
            search,
        }
    }

    fn score(&self, role: Role) -> i32 {
        let x = self.metrics.x_height.unwrap_or(0.);
        let use_case = match role {
            Role::Heading => {
                12 * i32::from(self.bold)
                    + 6 * i32::from(self.class == "Serif" || self.mood == "bold")
            }
            Role::Body => {
                12 * i32::from(self.regular)
                    + 6 * i32::from(x >= 0.45)
                    + 4 * i32::from(self.mood == "readable")
            }
        };
        use_case + 3 * i32::from(self.attached) - 12 * i32::from(self.class == "Text")
    }

    fn proximity(&self, other: &Self) -> i32 {
        let distance = |a: Option<f32>, b: Option<f32>| {
            a.zip(b)
                .map_or(10, |(a, b)| ((a - b).abs() * 100.).min(30.) as i32)
        };
        20 - distance(self.metrics.x_height, other.metrics.x_height)
            - distance(self.metrics.average_width, other.metrics.average_width)
    }

    pub fn contrasts(&self, other: &Self) -> bool {
        matches!(
            (self.class, other.class),
            ("Serif", "Sans") | ("Sans", "Serif")
        )
    }

    pub fn close_proportions(&self, other: &Self) -> bool {
        self.proximity(other) >= 10
    }

    fn partner(&self, other: &Self) -> i32 {
        self.proximity(other) + 24 * i32::from(self.contrasts(other))
            - 40 * i32::from(self.name == other.name)
    }
}

pub fn profiles(fonts: &Fonts, families: &[Family]) -> Vec<Profile> {
    families
        .iter()
        .filter_map(|f| Some(Profile::new(f, fonts.metrics(&f.name)?)))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub heading: Option<usize>,
    pub body: Option<usize>,
}

impl Choice {
    pub fn for_role(&self, role: Role) -> Option<usize> {
        match role {
            Role::Heading => self.heading,
            Role::Body => self.body,
        }
    }
}

pub struct Query<'a> {
    pub role: Option<Role>,
    pub heading: &'a str,
    pub body: &'a str,
    pub search: &'a str,
    pub similar: bool,
}

impl Query<'_> {
    pub fn rank(&self, faces: &[Profile]) -> Vec<Choice> {
        let search = self.search.to_lowercase();
        let words: Vec<_> = search.split_whitespace().collect();
        let matches = |p: &Profile| words.iter().all(|word| p.search.contains(word));
        let profile = |name: &str| faces.iter().find(|f| f.name.eq_ignore_ascii_case(name));
        let ranked = |role: Role, target: &str, locked: &str| {
            let from = profile(target);
            let partner = profile(locked);
            let fallback = tags(&target.to_lowercase(), FaceMetrics::default()).0;
            let mut rows = Vec::new();
            for (i, p) in faces.iter().enumerate() {
                if self.role.is_some() && !matches(p) {
                    continue;
                }
                let mut score = p.score(role);
                if let Some(other) = partner {
                    score += p.partner(other);
                }
                if from.is_none() && fallback != "Text" && p.class == fallback {
                    score += 24;
                }
                if self.similar {
                    if p.name.eq_ignore_ascii_case(target) {
                        continue;
                    }
                    if let Some(base) = from {
                        score += 4 * p.proximity(base) + 60 * i32::from(p.class == base.class);
                    }
                }
                if !search.is_empty() && p.name.eq_ignore_ascii_case(&search) {
                    score += 100;
                }
                rows.push((i, score));
            }
            rows.sort_by_key(|(_, score)| Reverse(*score));
            rows
        };
        let single = self.role.is_some();
        let headings = ranked(
            Role::Heading,
            self.heading,
            if single { self.body } else { "" },
        );
        let bodies = ranked(
            Role::Body,
            self.body,
            if single { self.heading } else { "" },
        );
        match self.role {
            Some(Role::Heading) => headings
                .into_iter()
                .map(|(i, _)| Choice {
                    heading: Some(i),
                    body: None,
                })
                .collect(),
            Some(Role::Body) => bodies
                .into_iter()
                .map(|(i, _)| Choice {
                    heading: None,
                    body: Some(i),
                })
                .collect(),
            None => {
                // Keep both a searched heading and a searched body discoverable without
                // scoring the entire Cartesian product on each keystroke.
                let mut pairs = std::collections::BTreeMap::new();
                for (left, right, reverse) in
                    [(&headings, &bodies, false), (&bodies, &headings, true)]
                {
                    for &(i, score) in left {
                        if !matches(&faces[i]) {
                            continue;
                        }
                        let partner = right
                            .iter()
                            .take(24)
                            .filter(|(j, _)| *j != i)
                            .map(|&(j, s)| (j, s + faces[i].partner(&faces[j])))
                            .max_by_key(|(_, s)| *s);
                        if let Some((j, s)) = partner {
                            pairs.insert(if reverse { (j, i) } else { (i, j) }, score + s);
                        }
                    }
                }
                let mut pairs: Vec<_> = pairs.into_iter().collect();
                pairs.sort_by_key(|(_, score)| Reverse(*score));
                pairs
                    .into_iter()
                    .map(|((h, b), _)| Choice {
                        heading: Some(h),
                        body: Some(b),
                    })
                    .collect()
            }
        }
    }
}
