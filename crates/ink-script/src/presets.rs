/// A script that ships with Ink. Its header describes it and its inputs.
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub source: &'static str,
}

macro_rules! presets {
    ($($category:literal: $($id:literal $name:literal),+;)*) => {
        &[$($(Preset {
            id: $id,
            name: $name,
            category: $category,
            source: include_str!(concat!("presets/", $id, ".js")),
        }),+),*]
    };
}

pub const PRESETS: &[Preset] = presets! {
    "Charts": "bar-chart" "Bar chart", "line-chart" "Line chart", "donut-chart" "Donut chart";
    "Diagrams": "flowchart" "Flow", "calendar" "Calendar month";
    "Patterns": "columns" "Columns", "dot-grid" "Dot grid", "radial-burst" "Radial burst", "waves" "Waves";
    "Styles": "color-ramp" "Color ramp", "type-scale" "Type scale";
};
