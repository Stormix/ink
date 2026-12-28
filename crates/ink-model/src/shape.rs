use super::*;

/// What a rectangle, ellipse, path, text or frame draws beyond its plain kind.
///
/// Each part only applies to the kinds it names and is kept, unused, on any other.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShapeStyle {
    /// Radii for the top left, top right, bottom right and bottom left corners of a rectangle or
    /// frame. They replace `Node::radius`, which rounds all four alike.
    pub corners: Option<[f32; 4]>,
    /// How far the rounded corners of a rectangle or frame ease into its sides, from 0 for plain
    /// arcs to 1.
    #[serde(
        skip_serializing_if = "smoothing::is_off",
        deserialize_with = "smoothing::read"
    )]
    pub smoothing: f32,
    /// Draws a rectangle as a regular polygon that touches its box. `Node::radius` rounds it.
    pub polygon: Option<Polygon>,
    /// Draws an ellipse as an arc, a pie slice or a ring.
    pub arc: Option<ArcShape>,
    /// Where an icon came from, for attribution and for finding it again.
    pub icon: Option<IconSource>,
    /// Marks a frame as a sticky note.
    pub note: Option<Note>,
    /// Draws a group as the combined outline of its layers, with the group's own paint. Subtract
    /// removes every later layer from the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boolean: Option<BooleanOp>,
    /// Sets a text layer along its own path. Files only name it when it is in use, so older
    /// versions of Ink can open the rest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_path: Option<TextPath>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Polygon {
    pub sides: u32,
}

impl Polygon {
    pub const MIN: u32 = 3;
    pub const MAX: u32 = 128;
}

impl Default for Polygon {
    fn default() -> Self {
        Self { sides: 3 }
    }
}

/// Part of an ellipse. The default covers all of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArcShape {
    /// Degrees clockwise from the right-hand side.
    pub start: f32,
    /// Degrees covered from `start`, clockwise when positive. ±360 is a whole turn.
    pub sweep: f32,
    /// Size of the hole as a share of the ellipse. Zero is a slice, one an open line.
    pub inner: f32,
}

impl Default for ArcShape {
    fn default() -> Self {
        Self {
            start: 0.,
            sweep: 360.,
            inner: 0.,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IconSource {
    pub library: String,
    pub name: String,
    pub license: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Note {
    pub status: NoteStatus,
    /// The session the note was sent to. Empty means whichever harness takes it.
    pub to: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteStatus {
    /// Only on the canvas.
    #[default]
    Open,
    /// Waiting for a harness.
    Sent,
    Done,
}

impl ShapeStyle {
    /// Follows a layer scaled as a whole. Sides, angles and proportions stay as they are.
    pub fn scale(&mut self, by: f32) {
        if let Some(corners) = &mut self.corners {
            *corners = corners.map(|radius| radius * by);
        }
        if let Some(text_path) = &mut self.text_path {
            text_path.scale(by);
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let finite = |value: f32| value.abs() <= 10_000_000.;
        if self
            .corners
            .is_some_and(|corners| !corners.into_iter().all(|r| r >= 0. && finite(r)))
        {
            return Err("corner radii must be zero or more".into());
        }
        smoothing::validate(self.smoothing)?;
        if self
            .polygon
            .is_some_and(|p| !(Polygon::MIN..=Polygon::MAX).contains(&p.sides))
        {
            return Err(format!(
                "a polygon needs {} to {} sides",
                Polygon::MIN,
                Polygon::MAX
            ));
        }
        if self.arc.is_some_and(|arc| {
            !finite(arc.start)
                || !(-360.0..=360.0).contains(&arc.sweep)
                || !(0.0..=1.0).contains(&arc.inner)
        }) {
            return Err(
                "an arc needs a sweep within one turn and an inner size from 0 to 1".into(),
            );
        }
        if self.icon.as_ref().is_some_and(|icon| {
            [&icon.library, &icon.name, &icon.license]
                .into_iter()
                .any(|text| text.is_empty() || text.len() > 256)
        }) {
            return Err("an icon needs a library, name and license".into());
        }
        if self.note.as_ref().is_some_and(|note| note.to.len() > 256) {
            return Err("a note's recipient is too long".into());
        }
        self.text_path.as_ref().map_or(Ok(()), TextPath::validate)
    }
}
