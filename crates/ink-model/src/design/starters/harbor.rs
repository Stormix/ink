use super::*;

pub fn build() -> Sheet {
    let mut s = Sheet::new(&[
        ("mode", &["light", "dark"]),
        ("density", &["roomy", "compact"]),
    ]);
    s.define(
        VariableKind::Color,
        &[
            ("palette/deep", "#0B4F6C"),
            ("palette/tide", "#5CC2D9"),
            ("palette/foam", "#EEF5F7"),
            ("palette/night", "#0D1C24"),
            ("accent", "=palette/deep"),
            ("on accent", "#FFFFFF"),
            ("surface", "#FFFFFF"),
            ("backdrop", "=palette/foam"),
            ("text", "#12272F"),
            ("text muted", "#54707B"),
            ("line", "#CBDCE2"),
            ("good", "#1F7A4D"),
            ("good soft", "#DDF2E6"),
            ("warning", "#8F5200"),
            ("warning soft", "#FCEBCF"),
        ],
    );
    s.themed(
        "mode",
        "dark",
        &[
            ("accent", "=palette/tide"),
            ("on accent", "=palette/night"),
            ("surface", "#152B35"),
            ("backdrop", "=palette/night"),
            ("text", "#E8F3F6"),
            ("text muted", "#9AB4BE"),
            ("line", "#2B4753"),
            ("good", "#7FDBA9"),
            ("good soft", "#173C2C"),
            ("warning", "#F4C27A"),
            ("warning soft", "#43300F"),
        ],
    );
    s.define(
        VariableKind::Number,
        &[
            ("space/tight", "6"),
            ("space/small", "10"),
            ("space/medium", "16"),
            ("space/large", "24"),
            ("radius/control", "8"),
            ("radius/card", "14"),
            ("type/caption", "12"),
            ("type/body", "14"),
            ("type/title", "19"),
        ],
    );
    s.themed(
        "density",
        "compact",
        &[
            ("space/tight", "4"),
            ("space/small", "6"),
            ("space/medium", "10"),
            ("space/large", "16"),
            ("type/caption", "11"),
            ("type/body", "13"),
            ("type/title", "16"),
        ],
    );
    s.define(VariableKind::Text, &[("font", "Segoe UI")]);

    for (id, name, primary, size) in [
        ("button-primary", "Button/Primary/Regular", true, "type/body"),
        ("button-primary-small", "Button/Primary/Small", true, "type/caption"),
        ("button-quiet", "Button/Quiet/Regular", false, "type/body"),
        ("button-quiet-small", "Button/Quiet/Small", false, "type/caption"),
    ] {
        let (block, inline) = if size == "type/body" {
            ("space/small", "space/medium")
        } else {
            ("space/tight", "space/small")
        };
        let base = row(id, name)
            .centered()
            .radius("radius/control")
            .pad(block, inline);
        let (base, ink) = if primary {
            (base.fill("accent"), "on accent")
        } else {
            (base.fill("surface").line("line", 1.), "text")
        };
        let mut label = text(&format!("{id}-label"), "Save changes", ink, "font", size, 600);
        label.0.name = "Label".into();
        s.component(base, vec![label]);
    }
    s.family(
        "Button",
        &[
            ("Kind", &["Primary", "Quiet"]),
            ("Size", &["Regular", "Small"]),
        ],
        &[
            ("button-primary", &["Primary", "Regular"]),
            ("button-primary-small", &["Primary", "Small"]),
            ("button-quiet", &["Quiet", "Regular"]),
            ("button-quiet-small", &["Quiet", "Small"]),
        ],
    );

    for (id, name, ink, soft, label) in [
        ("badge-good", "Badge/Good", "good", "good soft", "Arrived"),
        ("badge-warning", "Badge/Warning", "warning", "warning soft", "Delayed"),
    ] {
        let mut content = text(&format!("{id}-label"), label, ink, "font", "type/caption", 600);
        content.0.name = "Label".into();
        let base = row(id, name)
            .fill(soft)
            .radius("radius/control")
            .pad("space/tight", "space/small");
        s.component(base, vec![content]);
    }
    s.family(
        "Badge",
        &[("Tone", &["Good", "Warning"])],
        &[("badge-good", &["Good"]), ("badge-warning", &["Warning"])],
    );

    s.component(
        column("field", "Field").gap("space/tight").wide(260.),
        vec![text("field-label", "Vessel name", "text", "font", "type/caption", 600)],
    );
    s.add(
        "field",
        row("field-box", "Box")
            .fill("surface")
            .line("line", 1.)
            .radius("radius/control")
            .pad("space/small", "space/small")
            .stretch(),
    );
    s.add(
        "field-box",
        text("field-value", "Marigold", "text", "font", "type/body", 400),
    );

    s.component(
        row("berth", "Berth row")
            .spread()
            .gap("space/medium")
            .pad("space/small", "space/medium")
            .fill("surface")
            .wide(340.),
        vec![column("berth-copy", "Copy")],
    );
    s.add(
        "berth-copy",
        text("berth-title", "Marigold", "text", "font", "type/body", 600),
    );
    s.add(
        "berth-copy",
        text("berth-detail", "Berth 12, from Rotterdam", "text muted", "font", "type/caption", 400),
    );
    s.place("berth", "berth-badge", "badge-good", &[]);

    s.component(
        column("card", "Card")
            .fill("surface")
            .line("line", 1.)
            .radius("radius/card")
            .pad("space/large", "space/large")
            .gap("space/medium")
            .wide(340.),
        vec![
            text("card-title", "Arrivals today", "text", "font", "type/title", 650),
            text(
                "card-body",
                "Six vessels are due before the evening tide.",
                "text muted",
                "font",
                "type/body",
                400,
            )
            .stretch(),
            row("card-actions", "Actions").gap("space/small").slot(
                "Actions",
                &["button-primary", "button-quiet", "badge-good"],
            ),
        ],
    );
    s.place(
        "card-actions",
        "card-action",
        "button-primary",
        &[("button-primary-label", "Open schedule")],
    );

    s.add(
        "",
        column(OVERVIEW, "Overview")
            .fill("backdrop")
            .pad("space/large", "space/large")
            .gap("space/medium")
            .at(0., 600.),
    );
    s.place(OVERVIEW, "overview-card", "card", &[]);
    s.add(OVERVIEW, column("overview-list", "Berths"));
    s.place("overview-list", "overview-berth-1", "berth", &[]);
    s.place(
        "overview-list",
        "overview-berth-2",
        "berth",
        &[
            ("berth-copy/berth-title", "Northern Lark"),
            ("berth-copy/berth-detail", "Berth 4, from Bergen"),
        ],
    );
    s.add(OVERVIEW, row("overview-actions", "Actions").gap("space/small"));
    s.place(
        "overview-actions",
        "overview-quiet",
        "button-quiet",
        &[("button-quiet-label", "Assign berth")],
    );
    s.place("overview-actions", "overview-badge", "badge-warning", &[]);
    s
}
