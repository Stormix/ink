/// A guide and its optional references, available without a workspace.
#[derive(Clone, Copy, Debug)]
pub struct Skill {
    pub name: &'static str,
    pub description: &'static str,
    pub text: &'static str,
    references: &'static [(&'static str, &'static str)],
}

impl Skill {
    pub fn file(&self, path: &str) -> Option<&'static str> {
        if path == "SKILL.md" {
            return Some(self.text);
        }
        self.references
            .iter()
            .find_map(|&(name, text)| (name == path).then_some(text))
    }

    pub fn files(&self) -> Vec<&'static str> {
        let mut files = vec!["SKILL.md"];
        files.extend(self.references.iter().map(|&(path, _)| path));
        files.sort_unstable();
        files
    }
}

macro_rules! skills {
    ($($name:literal: $description:literal $(, $file:literal)*;)*) => {
        &[$(Skill {
            name: $name,
            description: $description,
            text: include_str!(concat!("../../../skills/", $name, "/SKILL.md")),
            references: &[$(
                ($file, include_str!(concat!("../../../skills/", $name, "/", $file))),
            )*],
        }),*]
    };
}

pub const SKILLS: &[Skill] = skills! {
    "ink-design": "Design web and mobile screens, layouts, components, posters and slides in Ink.",
        "references/components.md",
        "references/layout.md",
        "references/motion.md",
        "references/prototypes.md",
        "references/screens.md",
        "references/slides.md";
    "ink-diagram": "Draw flows, architecture and other diagrams as editable Ink layers.";
    "ink-research": "Collect references and findings on an Ink page before designing.";
    "ink-handoff": "Turn an Ink design into a precise specification or code.";
    "ink-scripts": "Write scripts that generate or edit many Ink layers at once.";
};
