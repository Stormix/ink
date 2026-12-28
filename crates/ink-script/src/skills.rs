/// A guide and its optional references, available without a workspace.
#[derive(Clone, Copy, Debug)]
pub struct Skill {
    pub name: &'static str,
    pub description: &'static str,
    pub text: &'static str,
    /// What an agent should know before it follows a skill that was not written for Ink.
    pub note: Option<&'static str>,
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
    ($($folder:literal, $note:expr => {
        $($name:literal: $description:literal $(, $file:literal)*;)*
    })*) => {
        &[$($(Skill {
            name: $name,
            description: $description,
            text: include_str!(concat!("../../../skills/", $folder, $name, "/SKILL.md")),
            note: $note,
            references: &[$(
                ($file, include_str!(concat!("../../../skills/", $folder, $name, "/", $file))),
            )*],
        },)*)*]
    };
}

const FOR_WEB_CODE: &str = "Jakub Krehel wrote this skill for web code. Here, apply its advice to layers on the canvas, and name the layer where it asks for a file and line. Skip steps that need files, a shell or a browser. When it names another skill, open that with read_skill as ink:NAME, such as ink:better-colors.";

pub const SKILLS: &[Skill] = skills! {
    "", None => {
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
    }
    "third-party/jakubkrehel/", Some(FOR_WEB_CODE) => {
        "better-accessibility": "Jakub Krehel’s checks for focus states, labels, target sizes, motion and zoom.",
            "focus-and-keyboard.md",
            "forms.md",
            "hit-areas.md",
            "motion-and-zoom.md",
            "reporting.md",
            "screen-readers.md",
            "semantics-and-aria.md";
        "better-colors": "Jakub Krehel’s guide to palettes, color roles, token names and contrast.",
            "color-formats.md",
            "color-usage.md",
            "contrast.md",
            "palette-generation.md",
            "palette-structure.md",
            "reporting.md",
            "token-naming.md";
        "better-interface": "Jakub Krehel’s full review of a screen or flow, with one ranked report.",
            "review-format.md";
        "better-layout": "Jakub Krehel’s guide to grouping, alignment, reading order and responsive structure.",
            "grouping-and-alignment.md",
            "reporting.md",
            "spacing-and-adaptivity.md";
        "better-motion": "Jakub Krehel’s guide to what should move, with durations, easing and distances.",
            "drag.md",
            "enter-exit.md",
            "icon-transitions.md",
            "layout-animation.md",
            "performance.md",
            "reporting.md",
            "slow-motion.md",
            "transitions.md";
        "better-typography": "Jakub Krehel’s guide to type scales, spacing, wrapping and punctuation.",
            "choosing-fonts.md",
            "css-cheat-sheet.md",
            "details-and-accessibility.md",
            "reporting.md",
            "spacing-and-sizing.md",
            "variable-fonts-and-opentype.md",
            "wrapping-and-punctuation.md";
        "better-ui": "Jakub Krehel’s guide to corner radius, optical alignment, shadows and icons.",
            "icons.md",
            "reporting.md",
            "surfaces.md";
        "better-writing": "Jakub Krehel’s guide to interface copy, from labels and errors to empty states.",
            "patterns.md",
            "reporting.md";
        "interface-review": "Jakub Krehel’s review of a code change for interface problems. Needs Git and a shell, so use it only when asked.",
            "removed-signals.md",
            "scope-resolution.md";
    }
};
