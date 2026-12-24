use super::*;

pub fn build() -> Sheet {
    let mut s = Sheet::new(&[("mode", &["light", "dark"])]);
    s.define(
        VariableKind::Color,
        &[
            ("palette/vermilion", "#C8321E"),
            ("palette/ember", "#FF8A70"),
            ("accent", "=palette/vermilion"),
            ("paper", "#F2F4F3"),
            ("ink", "#191C1B"),
            ("ink soft", "#59615E"),
            ("rule", "#191C1B"),
            ("rule soft", "#C5CCC9"),
        ],
    );
    s.themed(
        "mode",
        "dark",
        &[
            ("accent", "=palette/ember"),
            ("paper", "#171A19"),
            ("ink", "#EDF1EF"),
            ("ink soft", "#A3ADA9"),
            ("rule", "#EDF1EF"),
            ("rule soft", "#3A413E"),
        ],
    );
    s.define(
        VariableKind::Number,
        &[
            ("space/line", "6"),
            ("space/block", "14"),
            ("space/column", "28"),
            ("type/note", "12"),
            ("type/body", "15"),
            ("type/story", "22"),
            ("type/lead", "40"),
        ],
    );
    s.define(
        VariableKind::Text,
        &[("font/display", "Georgia"), ("font/text", "Segoe UI")],
    );

    s.component(
        column("masthead", "Masthead").gap("space/block").wide(560.),
        vec![
            shape("masthead-rule", "Rule", Kind::Rectangle, 560., 3.)
                .fill("rule")
                .stretch(),
            text(
                "masthead-title",
                "The river that moved a town",
                "ink",
                "font/display",
                "type/lead",
                400,
            )
            .leading(1.1)
            .stretch(),
            text(
                "masthead-note",
                "Words by Ilse Maarten. Eleven minutes.",
                "ink soft",
                "font/text",
                "type/note",
                400,
            ),
        ],
    );

    s.component(
        row("tag", "Tag"),
        vec![text("tag-label", "Field report", "accent", "font/text", "type/note", 650)],
    );

    s.component(
        column("story", "Story").gap("space/line").wide(266.),
        vec![
            shape("story-rule", "Rule", Kind::Rectangle, 266., 1.)
                .fill("rule")
                .stretch(),
            row("story-top", "Top").slot("Label", &["tag"]),
            text(
                "story-title",
                "Counting eels by lamplight",
                "ink",
                "font/display",
                "type/story",
                400,
            )
            .leading(1.2)
            .stretch(),
            text(
                "story-body",
                "Volunteers wade in at dusk with buckets, torches and a very old ledger.",
                "ink soft",
                "font/text",
                "type/body",
                400,
            )
            .leading(1.45)
            .stretch(),
        ],
    );
    s.place("story-top", "story-tag", "tag", &[]);

    s.component(
        row("quote", "Pull quote").gap("space/block").wide(560.),
        vec![
            shape("quote-bar", "Bar", Kind::Rectangle, 4., 64.).fill("accent"),
            text(
                "quote-text",
                "We never asked the water where it wanted to go.",
                "ink",
                "font/display",
                "type/story",
                400,
            )
            .leading(1.3)
            .stretch(),
        ],
    );

    for (id, name, current) in [
        ("entry", "Contents entry/Default", false),
        ("entry-current", "Contents entry/Current", true),
    ] {
        let ink = if current { "accent" } else { "ink" };
        let mut title = text(
            &format!("{id}-title"),
            "Letters from the estuary",
            ink,
            "font/display",
            "type/body",
            400,
        );
        title.0.name = "Title".into();
        let mut page = text(&format!("{id}-page"), "24", "ink soft", "font/text", "type/note", 400);
        page.0.name = "Page".into();
        s.component(
            row(id, name)
                .spread()
                .pad("space/line", "space/line")
                .wide(560.),
            vec![title, page],
        );
    }
    s.family(
        "Contents entry",
        &[("State", &["Default", "Current"])],
        &[("entry", &["Default"]), ("entry-current", &["Current"])],
    );

    s.add(
        "",
        column(OVERVIEW, "Overview")
            .fill("paper")
            .pad("space/column", "space/column")
            .gap("space/column")
            .at(0., 600.),
    );
    s.place(OVERVIEW, "overview-masthead", "masthead", &[]);
    let mut stories = row("overview-stories", "Stories").gap("space/column");
    stories.0.layout.align = Align::Start;
    s.add(OVERVIEW, stories);
    s.place("overview-stories", "overview-story-1", "story", &[]);
    s.place(
        "overview-stories",
        "overview-story-2",
        "story",
        &[
            ("story-top/story-tag/tag-label", "Essay"),
            ("story-title", "A map drawn from memory"),
            (
                "story-body",
                "Four neighbours sketch the same street and agree on almost nothing.",
            ),
        ],
    );
    s.place(OVERVIEW, "overview-entry", "entry-current", &[]);
    s
}
