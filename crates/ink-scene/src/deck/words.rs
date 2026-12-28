//! Text laid invisibly over a page, so that what its outlines say can be found and copied.

use super::window;
use crate::{
    Item, Scene,
    export::label,
    geometry, style,
    svg::layer_blur,
    text::{Cluster, Fonts, Turned, name},
};
use ink_model::{Kind, Rect, Source};
use krilla::{
    geom::{Point, Transform},
    num::NormalizedF32,
    paint::Fill,
    surface::Surface,
    text::{Font, GlyphId, KrillaGlyph},
};
use parley::FontData;
use skrifa::{
    FontRef, MetadataProvider, bitmap::BitmapData, instance::Size, raw::TableProvider,
    string::StringId,
};
use std::{collections::HashMap, sync::Arc};

/// The fonts a PDF embeds, and why it goes without the others.
#[derive(Default)]
pub struct Faces {
    known: HashMap<(u64, u32), Option<Face>>,
    pub warnings: Vec<String>,
}

struct Face {
    font: Font,
    family: String,
}

impl Faces {
    fn get(&mut self, data: &FontData) -> Option<Font> {
        let key = (data.data.id(), data.index);
        if !self.known.contains_key(&key) {
            let face = open(data).map_err(|why| self.warn(&why)).ok();
            self.known.insert(key, face);
        }
        self.known[&key].as_ref().map(|face| face.font.clone())
    }

    /// Goes without a font that could not be embedded. False if no text used it.
    pub fn refuse(&mut self, font: &Font) -> bool {
        let mut family = None;
        for face in self.known.values_mut() {
            if let Some(refused) = face.take_if(|face| face.font == *font) {
                family = Some(refused.family);
            }
        }
        let Some(family) = family else { return false };
        self.warn(&format!("{family} couldn’t be embedded"));
        true
    }

    fn warn(&mut self, why: &str) {
        let warning = format!("{why}, so text in it can’t be selected or searched");
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }
}

fn open(data: &FontData) -> Result<Face, String> {
    let unreadable = || "A font can’t be read".to_owned();
    let file = FontRef::from_index(data.data.as_ref(), data.index).map_err(|_| unreadable())?;
    let family = name(
        &file,
        [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME],
    );
    // Restricted fonts have only bit 1 set among the first four. Bits 8 and 9 forbid subsets and
    // outlines, which are what a PDF embeds.
    let rights = file.os2().map_or(0, |os2| os2.fs_type());
    if rights & 0xF == 2 || rights & 0x300 != 0 {
        return Err(format!("{family} has a license that forbids embedding it"));
    }
    // Krilla redraws every glyph of such a font as a picture, which would not stay invisible.
    if file.svg().is_ok() {
        return Err(format!("{family} is a color font"));
    }
    if file.outline_glyphs().format().is_none() {
        return Err(format!("{family} has no outlines to embed"));
    }
    let bytes: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(data.data.clone());
    // The default instance of a variable font will do, since only its advances are replaced.
    let font = Font::new(bytes.into(), data.index).ok_or_else(unreadable)?;
    Ok(Face { font, family })
}

/// The text of one layer.
pub struct Words {
    text: String,
    /// Maps the layer's own space onto the page.
    place: Transform,
    pieces: Vec<Piece>,
}

/// Neighboring glyphs in one font on one line.
struct Piece {
    /// Moves the piece to its place on a curve.
    turn: Option<Transform>,
    font: Font,
    size: f32,
    start: Point,
    glyphs: Vec<KrillaGlyph>,
}

impl Words {
    pub fn draw(&self, surface: &mut Surface) {
        surface.set_stroke(None);
        surface.set_fill(Some(Fill {
            opacity: NormalizedF32::ZERO,
            ..Fill::default()
        }));
        surface.push_transform(&self.place);
        for piece in &self.pieces {
            let font = piece.font.clone();
            if let Some(turn) = &piece.turn {
                surface.push_transform(turn);
            }
            surface.draw_glyphs(
                piece.start,
                &piece.glyphs,
                font,
                &self.text,
                piece.size,
                false,
            );
            if piece.turn.is_some() {
                surface.pop();
            }
        }
        surface.pop();
    }
}

/// The text that shows in `area`, in paint order, for a page with `unit` points per document unit.
pub fn read(
    scene: &Scene,
    fonts: &Fonts,
    area: Rect,
    unit: f32,
    faces: &mut Faces,
    warnings: &mut Vec<String>,
) -> Vec<Words> {
    let mut words = vec![];
    for item in &scene.items {
        let blank = item.node.text.trim().is_empty();
        if item.node.kind != Kind::Text || blank || !item.visible || !is_painted(item) {
            continue;
        }
        let Some(window) = window(scene, item, area) else {
            continue;
        };
        if geometry::intersect(item.reach, window).is_none() {
            continue;
        }
        // Blurring can be meant to hide what a text says.
        if is_blurred(scene, item) {
            warnings.push(format!(
                "{}: blurred text can’t be selected or searched",
                label(item)
            ));
            continue;
        }
        let (pieces, complete) = match fonts.turned(&item.node, item.local) {
            Some(clusters) => turned(item, clusters, window, faces),
            None => pieces(item, fonts, window, faces),
        };
        if !complete {
            warnings.push(format!(
                "{}: some symbols can’t be selected or searched",
                label(item)
            ));
        }
        let t = item
            .world
            .post_translate(-area.x, -area.y)
            .post_scale(unit, unit);
        words.push(Words {
            text: item.node.text.clone(),
            place: matrix(t),
            pieces,
        });
    }
    words
}

/// Leaves out what is cut off by `window`. False if some glyphs cannot be written as text.
fn pieces(item: &Item, fonts: &Fonts, window: Rect, faces: &mut Faces) -> (Vec<Piece>, bool) {
    let mut pieces = vec![];
    let mut complete = true;
    let wrap = crate::wrap(&item.node, item.local);
    for run in fonts.runs(&item.node, wrap, Some(item.local.height)) {
        let Some(font) = faces.get(&run.font) else {
            continue;
        };
        let Ok(file) = FontRef::from_index(run.font.data.as_ref(), run.font.index) else {
            continue;
        };
        let mut open: Option<Piece> = None;
        for cluster in run.clusters {
            let spot = Rect {
                x: cluster.x,
                y: run.top,
                width: cluster.width,
                height: run.bottom - run.top,
            };
            let shown = geometry::intersect(geometry::cover(item.world, spot), window)
                .is_some_and(|shown| shown.width > 0. && shown.height > 0.);
            let plain = cluster.glyphs.iter().all(|glyph| is_plain(&file, glyph.id));
            if !shown || !plain {
                complete &= plain || !shown;
                pieces.extend(open.take());
                continue;
            }
            let piece = open.get_or_insert_with(|| Piece {
                turn: None,
                font: font.clone(),
                size: run.size,
                start: Point::from_xy(cluster.x, run.baseline),
                glyphs: vec![],
            });
            piece.glyphs.extend(glyphs(&cluster, run.size));
        }
        pieces.extend(open);
    }
    (pieces, complete)
}

/// `pieces` for text on a path, where every cluster has a direction of its own.
fn turned(
    item: &Item,
    clusters: Vec<Turned>,
    window: Rect,
    faces: &mut Faces,
) -> (Vec<Piece>, bool) {
    let mut pieces = vec![];
    let mut complete = true;
    for Turned {
        font,
        size,
        cluster,
        place,
    } in clusters
    {
        let Some(face) = faces.get(&font) else {
            continue;
        };
        let Ok(file) = FontRef::from_index(font.data.as_ref(), font.index) else {
            continue;
        };
        let spot = Rect {
            x: 0.,
            y: -size,
            width: cluster.width,
            height: size * 1.25,
        };
        let spot = geometry::cover(item.world.pre_concat(place), spot);
        let shown = geometry::intersect(spot, window)
            .is_some_and(|shown| shown.width > 0. && shown.height > 0.);
        if !shown {
            continue;
        }
        if !cluster.glyphs.iter().all(|glyph| is_plain(&file, glyph.id)) {
            complete = false;
            continue;
        }
        pieces.push(Piece {
            turn: Some(matrix(place)),
            font: face.clone(),
            size,
            start: Point::from_xy(0., 0.),
            glyphs: glyphs(&cluster, size).collect(),
        });
    }
    (pieces, complete)
}

fn glyphs(cluster: &Cluster, size: f32) -> impl Iterator<Item = KrillaGlyph> {
    cluster.glyphs.iter().map(move |glyph| {
        KrillaGlyph::new(
            GlyphId::new(glyph.id),
            glyph.advance / size,
            glyph.x / size,
            // Fonts count upwards.
            -glyph.y / size,
            0.,
            cluster.text.clone(),
            None,
        )
    })
}

fn matrix(t: tiny_skia::Transform) -> Transform {
    Transform::from_row(t.sx, t.ky, t.kx, t.sy, t.tx, t.ty)
}

/// Whether a glyph can be embedded as an outline. Krilla redraws the others as pictures, which
/// would not stay invisible, and a missing glyph has no text of its own.
fn is_plain(font: &FontRef, id: u32) -> bool {
    let glyph = skrifa::GlyphId::new(id);
    let picture = || {
        let strike = font.bitmap_strikes();
        let bitmap = strike.glyph_for_size(Size::unscaled(), glyph);
        bitmap.is_some_and(|bitmap| matches!(bitmap.data, BitmapData::Png(_)))
    };
    id != 0 && id <= u32::from(u16::MAX) && font.color_glyphs().get(glyph).is_none() && !picture()
}

fn is_painted(item: &Item) -> bool {
    let mut paints = item.node.fills(item.local.width, item.local.height);
    paints.extend(item.node.stroke_style().into_iter().flat_map(|s| s.paints));
    paints.iter().any(|paint| match &paint.source {
        Source::Solid { color } => style::color(color).alpha() > 0.,
        _ => true,
    }) || style::tints(item).any(|(_, paint)| match &paint.source {
        Source::Solid { color } => style::color(color).alpha() > 0.,
        _ => true,
    })
}

fn is_blurred(scene: &Scene, item: &Item) -> bool {
    std::iter::successors(Some(item), |item| {
        item.parent_index.map(|parent| &scene.items[parent])
    })
    .any(|item| layer_blur(&item.node.effects()) > 0. || crate::paint::has_motion(&item.node))
}
