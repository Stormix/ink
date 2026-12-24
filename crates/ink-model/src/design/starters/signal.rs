use super::*;

pub fn build() -> Sheet {
    let mut s = Sheet::new(&[
        ("mode", &["light", "dark"]),
        ("device", &["desktop", "phone"]),
    ]);
    s.define(
        VariableKind::Color,
        &[
            ("palette/lime", "#C6F04D"),
            ("palette/moss", "#3E5C00"),
            ("palette/coal", "#14161A"),
            ("accent", "=palette/moss"),
            ("on accent", "#FFFFFF"),
            ("ground", "#E4E7EC"),
            ("panel", "#F8F9FB"),
            ("track", "#CDD2DB"),
            ("text", "=palette/coal"),
            ("text muted", "#565E6C"),
        ],
    );
    s.themed(
        "mode",
        "dark",
        &[
            ("accent", "=palette/lime"),
            ("on accent", "=palette/coal"),
            ("ground", "=palette/coal"),
            ("panel", "#22262D"),
            ("track", "#3B424D"),
            ("text", "#F2F4F7"),
            ("text muted", "#A5AEBB"),
        ],
    );
    s.define(
        VariableKind::Number,
        &[
            ("space/small", "8"),
            ("space/medium", "14"),
            ("space/large", "20"),
            ("radius/panel", "18"),
            ("radius/pill", "999"),
            ("type/label", "12"),
            ("type/control", "14"),
            ("type/figure", "38"),
            ("tile/width", "210"),
        ],
    );
    s.themed(
        "device",
        "phone",
        &[
            ("space/large", "16"),
            ("type/label", "13"),
            ("type/control", "16"),
            ("type/figure", "32"),
            ("tile/width", "164"),
        ],
    );
    s.define(VariableKind::Text, &[("font", "Bahnschrift, Segoe UI")]);
    s.define(VariableKind::Boolean, &[("show trend", "true")]);
    s.themed("device", "phone", &[("show trend", "false")]);

    for (id, name, on) in [
        ("toggle-on", "Toggle/On", true),
        ("toggle-off", "Toggle/Off", false),
    ] {
        let mut base = shape(id, name, Kind::Frame, 44., 26.)
            .fill(if on { "accent" } else { "track" })
            .radius("radius/pill");
        base.0.clip = true;
        let knob = shape(&format!("{id}-knob"), "Knob", Kind::Ellipse, 20., 20.)
            .fill(if on { "on accent" } else { "panel" })
            .at(if on { 21. } else { 3. }, 3.);
        s.component(base, vec![knob]);
    }
    s.family(
        "Toggle",
        &[("State", &["On", "Off"])],
        &[("toggle-on", &["On"]), ("toggle-off", &["Off"])],
    );

    for (id, name, primary) in [
        ("pill", "Pill/Solid", true),
        ("pill-plain", "Pill/Plain", false),
    ] {
        let mut label = text(
            &format!("{id}-label"),
            "Start run",
            if primary { "on accent" } else { "text" },
            "font",
            "type/control",
            600,
        );
        label.0.name = "Label".into();
        s.component(
            row(id, name)
                .centered()
                .fill(if primary { "accent" } else { "track" })
                .radius("radius/pill")
                .pad("space/small", "space/large"),
            vec![label],
        );
    }
    s.family(
        "Pill",
        &[("Style", &["Solid", "Plain"])],
        &[("pill", &["Solid"]), ("pill-plain", &["Plain"])],
    );

    s.component(
        column("tile", "Metric tile")
            .fill("panel")
            .radius("radius/panel")
            .pad("space/large", "space/large")
            .gap("space/small")
            .wide(210.)
            .bind("width", "tile/width"),
        vec![
            text("tile-label", "Requests a second", "text muted", "font", "type/label", 500),
            text("tile-figure", "4,182", "text", "font", "type/figure", 600),
            text("tile-trend", "Up 6% since noon", "accent", "font", "type/label", 600)
                .bind("visible", "show trend"),
        ],
    );

    s.component(
        row("setting", "Setting row")
            .spread()
            .gap("space/medium")
            .pad("space/small", "space/small")
            .wide(400.),
        vec![text("setting-label", "Pause on errors", "text", "font", "type/control", 500)],
    );
    s.place("setting", "setting-toggle", "toggle-on", &[]);

    let mut meter = shape("meter", "Meter", Kind::Frame, 400., 10.)
        .fill("track")
        .radius("radius/pill");
    meter.0.clip = true;
    s.component(
        meter,
        vec![shape("meter-value", "Value", Kind::Rectangle, 264., 10.)
            .fill("accent")
            .radius("radius/pill")],
    );

    s.component(
        column("panel", "Panel")
            .fill("panel")
            .radius("radius/panel")
            .pad("space/large", "space/large")
            .gap("space/medium"),
        vec![
            text("panel-title", "Nightly build", "text", "font", "type/control", 650),
            column("panel-content", "Content")
                .gap("space/medium")
                .slot("Content", &["setting", "meter", "tile", "pill"]),
        ],
    );
    s.place("panel-content", "panel-meter", "meter", &[]);
    s.place("panel-content", "panel-setting", "setting", &[]);

    s.add(
        "",
        column(OVERVIEW, "Overview")
            .fill("ground")
            .pad("space/large", "space/large")
            .gap("space/medium")
            .at(0., 600.),
    );
    s.add(OVERVIEW, row("overview-tiles", "Tiles").gap("space/medium"));
    s.place("overview-tiles", "overview-tile-1", "tile", &[]);
    s.place(
        "overview-tiles",
        "overview-tile-2",
        "tile",
        &[
            ("tile-label", "Error budget"),
            ("tile-figure", "91.4%"),
            ("tile-trend", "On target"),
        ],
    );
    s.place(OVERVIEW, "overview-panel", "panel", &[]);
    s.add(OVERVIEW, row("overview-pills", "Actions").gap("space/small"));
    s.place("overview-pills", "overview-pill-1", "pill", &[]);
    s.place(
        "overview-pills",
        "overview-pill-2",
        "pill-plain",
        &[("pill-plain-label", "View log")],
    );
    s
}
