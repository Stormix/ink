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
        let path = path.strip_prefix("./").unwrap_or(path);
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

    /// Kinds of work, each with the references it needs, so an agent gets them in one answer.
    pub fn tasks(&self) -> &'static [Task] {
        let listed = TASKS.iter().find(|(skill, _)| *skill == self.name);
        listed.map_or(&[], |(_, tasks)| tasks)
    }
}

pub type Task = (&'static str, &'static [&'static str]);

const DIRECTION: &str = "references/direction.md";

const TASKS: &[(&str, &[Task])] = &[(
    "ink-design",
    &[
        ("web_page", &[DIRECTION, "references/web-pages.md"]),
        ("screen", &[DIRECTION, "references/screens.md"]),
        ("slides", &[DIRECTION, "references/slides.md"]),
        ("data", &[DIRECTION, "references/data.md"]),
        ("poster", &[DIRECTION]),
        ("variations", &[DIRECTION]),
        ("components", &["references/components.md"]),
        ("prototype", &["references/prototypes.md"]),
        ("motion", &["references/motion.md"]),
    ],
)];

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

const FOR_WEB_MOTION: &str = "Jakub Antalik wrote this skill for web code. Here, use its choices, durations, easing and distances for motion on the canvas, and leave its CSS and JavaScript out of the design. Skip steps that need files, a shell or a browser. When it names another skill, open that with read_skill as ink:NAME, such as ink:transitions-dev.";

pub const SKILLS: &[Skill] = skills! {
    "", None => {
        "ink-design": "Design web and mobile screens, layouts, components, posters and slides in Ink.",
            "references/components.md",
            "references/data.md",
            "references/direction.md",
            "references/layout.md",
            "references/motion.md",
            "references/prototypes.md",
            "references/screens.md",
            "references/slides.md",
            "references/web-pages.md";
        "ink-diagram": "Draw flows, architecture and other diagrams as editable Ink layers.";
        "ink-research": "Collect references and findings on an Ink page before designing.";
        "ink-handoff": "Turn an Ink design into a precise specification or code.";
        "ink-shader": "Write a shader fill or effect from a description or an image, check it and apply it.";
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
    "third-party/jakubantalik/", Some(FOR_WEB_MOTION) => {
        "transitions-dev": "Jakub Antalik’s transition recipes for dropdowns, tabs, toasts and other parts of an interface.",
            "01-card-resize.md",
            "02-number-pop-in.md",
            "03-notification-badge.md",
            "04-text-states-swap.md",
            "05-menu-dropdown.md",
            "06-modal.md",
            "07-panel-reveal.md",
            "08-page-side-by-side.md",
            "09-icon-swap.md",
            "10-success-check.md",
            "11-avatar-group-hover.md",
            "12-error-state-shake.md",
            "13-input-clear-dissolve.md",
            "14-skeleton-reveal.md",
            "15-shimmer-text.md",
            "16-tabs-sliding.md",
            "17-tooltip.md",
            "18-texts-reveal.md",
            "19-card-tilt.md",
            "20-plus-menu-morph.md",
            "21-accordion.md",
            "22-toast.md",
            "23-like-button.md",
            "24-learn-more-hover.md",
            "25-checkbox-check.md",
            "26-spinning-counter.md",
            "27-toggle.md",
            "28-thinking-states.md",
            "29-reasoning-stream.md",
            "30-streaming-text.md",
            "31-matrix-loader.md",
            "32-banner-stacking.md",
            "33-text-morph.md",
            "34-text-swap-soft.md",
            "35-donut-chart.md",
            "36-number-subtle-change.md",
            "37-to-do-reorder.md",
            "38-magnetic-slider.md",
            "39-button-press-and-hover.md",
            "40-button-loading.md",
            "41-focus-ring.md",
            "42-floating-label.md",
            "43-radio.md",
            "44-drawer-sheet.md",
            "45-progress-bar.md",
            "46-spinner.md",
            "47-chip-add-and-remove.md",
            "48-list-row-enter-and-exit.md",
            "49-carousel.md",
            "50-pagination.md",
            "51-file-dropzone.md",
            "52-rating-stars.md",
            "53-copy-to-clipboard.md",
            "54-table-sort-reorder.md",
            "LICENSE.txt",
            "_root.css";
        "transitions-polish": "Jakub Antalik’s rules for tuning durations, easing, distances and stagger.",
            "LICENSE.txt",
            "_refine-rules.md",
            "_root.css";
    }
};
