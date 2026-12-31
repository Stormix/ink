//! A new sheet, a picture, or a page in the browser, each in its own draft.

mod sizing;
pub(crate) use sizing::{reset_sheet_picker, sheet_picker};

use std::path::PathBuf;

use crate::widgets::Button;
use ink_agent::web::canvas::Site;
use ink_model::{Document, Fill, ImageFit, Kind, Node};
use rune::{
    Color, El, FileDialogOptions, Icon, LineCap, ScrollSpec, Shape, TextEdit, Tx, col, el, row,
    text,
};
use rune_kit::{ButtonVariant, Dialog, TextInput};

use super::layout::START as WIDTH;
use crate::{
    browser, edit,
    files::{self, Found, Loaded},
    icons::{self, icon},
    interchange, paste_html,
    settings::{Action, t, tf},
    state::{Ink, new_id},
    tabs,
    theme::{ink, kit, space},
    widgets::keyboard_button,
};

const FOOT: f32 = 112.;
const ADDRESS: &str = "home-web-address";

#[derive(Default)]
pub(super) struct Start {
    selected: usize,
    picker_hint: Option<Sheet>,
    sizing: sizing::Drawing,
    web: Option<Web>,
    dropping: Option<String>,
}

impl Start {
    pub(super) fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.sizing.poll(now, tx)
    }

    pub(super) fn address_open(&self) -> bool {
        self.web.is_some()
    }
}

#[derive(Default)]
struct Web {
    address: TextEdit,
    error: Option<String>,
}

#[derive(Clone, Copy)]
struct Sheet {
    name: &'static str,
    width: u16,
    height: u16,
}

const SHEETS: [Sheet; 6] = [
    Sheet::new("Phone", 390, 844),
    Sheet::new("Tablet", 820, 1180),
    Sheet::new("Desktop", 1440, 900),
    Sheet::new("Square", 1080, 1080),
    Sheet::new("Story", 1080, 1920),
    Sheet::new("A4", 595, 842),
];

impl Sheet {
    fn size(self) -> [f32; 2] {
        [f32::from(self.width), f32::from(self.height)]
    }

    const fn new(name: &'static str, width: u16, height: u16) -> Self {
        Self {
            name,
            width,
            height,
        }
    }

    fn dimensions(self) -> String {
        format!("{} × {}", self.width, self.height)
    }

    fn scaled(self, scale: f32) -> [f32; 2] {
        [self.width, self.height].map(|n| (f32::from(n) * scale).round())
    }
}

fn make(s: &mut Ink) {
    let size = if ink().wet.is_some() {
        s.home.start.sizing.size
    } else {
        SHEETS[s.home.start.selected].size()
    };
    create_sheet(s, size);
}

pub(crate) fn create_sheet(s: &mut Ink, size: [f32; 2]) {
    add_sheet(s, size, Document::default());
}

pub(super) fn from_search(s: &mut Ink) {
    let name = s.home.query.text.trim().to_owned();
    add_sheet(
        s,
        SHEETS[0].size(),
        Document {
            name,
            ..Document::default()
        },
    );
}

fn add_sheet(s: &mut Ink, size: [f32; 2], mut doc: Document) {
    let name = SHEETS
        .iter()
        .find(|sheet| sheet.size() == size)
        .map_or("Sheet", |sheet| sheet.name);
    let id = new_id("frame");
    let frame = Node {
        id: id.clone(),
        kind: Kind::Frame,
        name: t(name).to_owned(),
        width: size[0],
        height: size[1],
        clip: true,
        fill: edit::solid("#FFFFFF"),
        ..Node::default()
    };
    doc.roots.push(id.clone());
    doc.nodes.insert(id.clone(), frame);
    files::add_document(s, doc, vec![], move |s, tab| {
        tabs::with(s, tab, |s| {
            s.select(vec![id]);
            s.zoom_to(None, 1.);
        });
    });
}

fn picture(s: &mut Ink, path: PathBuf) {
    let library = s.library.clone();
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let title = name.clone();
    files::bring_in(
        s,
        name.clone(),
        Some(files::source(&path)),
        t("The picture couldn’t be opened").into(),
        move || {
            let (asset, [width, height]) = files::picture_asset(&path)?;
            let image = new_id("asset");
            let node = Node {
                id: new_id("image"),
                name: name.clone(),
                width,
                height,
                fill: Some(Fill::Image {
                    asset: image.clone(),
                    fit: ImageFit::Cover,
                }),
                ..Node::default()
            };
            let mut doc = Document {
                name,
                ..Document::default()
            };
            doc.assets.insert(image, asset);
            doc.roots.push(node.id.clone());
            doc.nodes.insert(node.id.clone(), node);
            let owner = files::create(&library, doc)?;
            Ok(Found::New(Loaded {
                owner,
                notes: vec![],
            }))
        },
        move |s, tab| {
            tabs::with(s, tab, |s| s.say(title, t("Picture placed in a new draft")));
        },
    );
}

fn choose_picture(_: &mut Ink, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: t("Open picture").into(),
        filters: vec![(
            t("Pictures").into(),
            files::IMAGES.iter().map(|s| s.to_string()).collect(),
        )],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, |s: &mut Ink, answer, _| match answer {
        Ok(Some(path)) => picture(s, path),
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
    });
}

pub(super) fn drop_files(s: &mut Ink, paths: &[PathBuf], _: &mut Tx) {
    s.home.start.dropping = None;
    for path in paths {
        if files::is_image(path) {
            picture(s, path.clone());
        } else {
            files::open_path(s, path.clone());
        }
    }
}

pub(super) fn drop_target(s: &Ink, root: El) -> El {
    root.on_drop_files(drop_files)
        .on_drop_hover(|s: &mut Ink, over, tx| {
            s.home.start.dropping = match tx.drag_paths() {
                Some([path]) if over && files::is_image(path) => path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned()),
                _ => None,
            };
        })
        .children(s.home.start.dropping.as_deref().map(|name| {
            let k = kit();
            el().key("home-drop")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(k.c.scrim)
                .center()
                .child(
                    col()
                        .size(536., 228.)
                        .fill(k.c.surface_float)
                        .border(2., Color::srgb(0x0a2bff))
                        .role("status")
                        .px(space::GROUP)
                        .pt(52.)
                        .items_center()
                        .child(icon(&icons::IMAGE, 32.).color(k.c.icon_base))
                        .child(
                            text(tf("Drop {0} to create a draft", &[name]))
                                .mt(space::GROUP)
                                .font(ink().title)
                                .truncate(),
                        )
                        .child(
                            text(t("The picture will be placed on the first page."))
                                .mt(space::EDGE)
                                .font(ink().reading)
                                .color(k.c.text_muted),
                        ),
                )
        }))
}

fn web(s: &mut Ink, tx: &mut Tx) {
    s.home.start.web = Some(Web::default());
    tx.focus_when_shown(ADDRESS, false);
}

fn cancel(s: &mut Ink) {
    s.home.start.web = None;
}

fn submit(s: &mut Ink, tx: &mut Tx) {
    let Some(web) = &mut s.home.start.web else {
        return;
    };
    // The browser routes links without a lowercase HTTP(S) prefix to the OS.
    let mut address = web.address.text.trim().to_owned();
    if let Some(end) = address.find("://") {
        address[..end].make_ascii_lowercase();
    }
    let site = match Site::parse(&address) {
        Ok(site) => site,
        Err(error) => {
            web.error = Some(error.to_string());
            tx.focus_when_shown(ADDRESS, false);
            return;
        }
    };
    cancel(s);
    files::add_document(s, Document::default(), vec![], move |s, tab| {
        s.link.post(Box::new(move |s, tx| {
            tabs::with(s, tab, |s| browser::panel::follow(s, site.url(), tx));
        }));
    });
}

pub(super) fn dialog(s: &Ink, layer: &mut Vec<El>) {
    let Some(web) = &s.home.start.web else { return };
    let k = &*kit();
    let input = TextInput::new(&web.address)
        .label(t("Web address"))
        .placeholder("https://example.com")
        .width(None)
        .height(32.)
        .on_edit(|s: &mut Ink| &mut s.home.start.web.as_mut().unwrap().address)
        .on_submit(submit)
        .build(k)
        .key(ADDRESS)
        .on_input_change(|s: &mut Ink, _| {
            if let Some(web) = &mut s.home.start.web {
                web.error = None;
            }
        });
    let body = col()
        .w_full()
        .px(space::GROUP)
        .gap(space::ROW)
        .child(
            text(t(
                "Open the page in a new draft, then choose what to bring onto the canvas.",
            ))
            .font(ink().reading)
            .color(k.c.text_weak)
            .wrap(),
        )
        .child(
            text(t("Web address"))
                .mt(space::EDGE)
                .font(k.ty.ui)
                .color(k.c.text_muted),
        )
        .child(input)
        .children(
            web.error
                .as_ref()
                .map(|message| text(message.as_str()).role("alert").wrap_anywhere()),
        );
    let footer = row()
        .gap(space::ROW)
        .child(
            Button::new(t("Cancel"))
                .on_press(cancel)
                .build(k)
                .w(86.)
                .key("home-web-cancel"),
        )
        .child(
            Button::new(t("Open in browser"))
                .variant(ButtonVariant::Contrast)
                .disabled(web.address.text.trim().is_empty())
                .on_press(submit)
                .build(k)
                .w(160.)
                .key("home-web-open"),
        );
    Dialog::new("home-web-dialog", t("Start from a web page"))
        .open(true)
        .focus_return("home-web")
        .close_button(false)
        .width(480.)
        .height(328.)
        .body_padded(false)
        .child(body)
        .footer(footer)
        .on_close(cancel)
        .build(k, layer);
}

fn study(sheet: Sheet) -> El {
    let c = ink();
    let mono = kit().ty.mono;
    let mut lines = Shape::new();
    for step in 1..78 {
        let d = step as f32 * 6.;
        lines = lines.line(
            [d.min(240.), (d - 240.).max(0.)],
            [(d - 228.).max(0.), d.min(228.)],
            1.,
            LineCap::Butt,
            c.context.hatch.alpha(0.14),
        );
    }
    let outlines = SHEETS.map(|preset| {
        let [w, h] = preset.scaled(0.108);
        el().absolute(16., 214. - h)
            .size(w, h)
            .border(1., c.context.text_off)
    });
    let [w, h] = sheet.scaled(0.108);
    let mut corners = Shape::new();
    for (x, dx) in [(0., 10.), (w + 8., -10.)] {
        for (y, dy) in [(0., 10.), (h + 8., -10.)] {
            corners = corners
                .line([x, y], [x + dx, y], 1.5, LineCap::Butt, c.selection)
                .line([x, y], [x, y + dy], 1.5, LineCap::Butt, c.selection);
        }
    }
    let chosen = el()
        .absolute(16., 214. - h)
        .size(w, h)
        .radial_gradient(
            [0.5, 1.35],
            [w * 1.7, h * 1.3],
            [
                (0., Color::srgb(0x000208)),
                (0.44, Color::srgb(0x000208)),
                (0.52, Color::srgb(0x000b4a)),
                (0.60, Color::srgb(0x0a2bff)),
                (0.70, Color::srgb(0x4f97ff)),
                (0.83, Color::srgb(0xc2dcff)),
                (0.95, Color::srgb(0xf4f8ff)),
            ],
        )
        .border(1., c.selection)
        .child(
            text(sheet.height.to_string())
                .absolute(5., 5.)
                .font(mono)
                .color(Color::srgb(0x000b4a)),
        )
        .child(
            el().absolute(0., h - 17.)
                .w(w)
                .center()
                .child(text(sheet.width.to_string()).font(mono).color(Color::WHITE)),
        );
    el().key("home-size-study")
        .size(240., 228.)
        .shrink_by(0.)
        .fill(c.context.cell)
        .a11y_hidden()
        .shape(lines)
        .children(outlines)
        .child(chosen)
        .child(
            el().absolute(12., 210. - h)
                .size(w + 8., h + 8.)
                .shape(corners),
        )
        .child(el().absolute(16., 0.).size(1., 228.).fill(c.context.hatch))
        .child(el().absolute(0., 214.).size(240., 1.).fill(c.context.hatch))
}

fn choice(label: &str, symbol: El, hint: &str, height: f32, color: Color) -> El {
    let k = &*kit();
    keyboard_button(
        k.interactive(
            row()
                .w_full()
                .h(height)
                .shrink_by(0.)
                .items_center()
                .pr(space::ROW)
                .role("button")
                .label(label)
                .child(el().w(26.).center().child(symbol))
                .child(
                    text(label)
                        .ml(space::LABEL)
                        .font(k.ty.ui)
                        .color(color)
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .child(text(hint).font(k.ty.mono).color(k.c.text_muted)),
        ),
    )
}

fn preset(index: usize, sheet: Sheet, active: bool) -> El {
    let k = &*kit();
    let name = t(sheet.name);
    let dimensions = sheet.dimensions();
    let hint = if sheet.name == "A4" {
        "210 × 297 mm"
    } else {
        &dimensions
    };
    let [w, h] = sheet.scaled(15. / f32::from(sheet.width.max(sheet.height)));
    let symbol = el().size(w, h).border(1., k.c.icon_muted);
    let item = choice(
        name,
        symbol,
        hint,
        26.,
        if active { ink().on_row } else { k.c.text_base },
    )
    .key(format!("home-size-{}", sheet.name.to_ascii_lowercase()))
    .label(format!("{name}, {hint}"))
    .checked(active)
    .on_press(move |s: &mut Ink, tx: &mut Tx| {
        s.home.start.selected = index;
        s.home.start.sizing.choose(sheet.size(), true, tx);
    });
    if active { item.fill(ink().row) } else { item }
}

fn source(
    key: &str,
    label: &str,
    hint: &str,
    glyph: &'static Icon,
    press: fn(&mut Ink, &mut Tx),
) -> El {
    let k = &*kit();
    let item = choice(
        t(label),
        icon(glyph, 16.).color(k.c.icon_base),
        hint,
        if ink().wet.is_some() {
            27.
        } else {
            space::REGULAR
        },
        k.c.text_weak,
    )
    .key(key)
    .on_press(press);
    crate::wet::quiet(key.to_owned(), crate::wet::From::Left, k.c.bg_base, item)
}

pub(super) fn view(s: &Ink, height: f32) -> El {
    let k = &*kit();
    let start = &s.home.start;
    let sheet = SHEETS[start.selected];
    let wet = ink().wet.is_some();
    let compact = height < 700.;
    let top = if wet {
        50.
    } else if compact {
        50.
    } else {
        52.
    };
    let header = if wet {
        start.sizing.header(top, s.window_controls.get()[1] > 0.)
    } else {
        el().size(WIDTH, top)
            .shrink_by(0.)
            .child(
                text(t("New sheet"))
                    .absolute(space::EDGE, 14.)
                    .w(110.)
                    .truncate()
                    .font(ink().panel_title),
            )
            .children((!compact).then(|| {
                text(t("At one scale"))
                    .absolute(space::EDGE, 33.)
                    .font(k.ty.mono)
                    .color(k.c.text_muted)
            }))
    };
    let shortcut = Action::find("new")
        .map(|action| action.caps().join(" "))
        .unwrap_or_default();
    let body = col()
        .key("home-start-scroll")
        .w_full()
        .h((height - top - if wet { 67. } else { FOOT }).max(0.))
        .px(space::EDGE)
        .scroll(ScrollSpec::default())
        .children(wet.then(|| start.sizing.drawing().mb(9.)))
        .children((!wet && !compact).then(|| study(sheet).mb(space::ROW)))
        .children(SHEETS.into_iter().enumerate().map(|(i, sheet)| {
            if wet {
                start.sizing.preset(i, sheet)
            } else {
                preset(i, sheet, start.selected == i)
            }
        }))
        .child(
            text(t("Or start from"))
                .h(if wet { 22. } else { 25. })
                .mt(if wet { 22. } else { space::GROUP })
                .shrink_by(0.)
                .font(k.ty.ui_medium),
        )
        .child(source(
            "home-web",
            "A web page",
            t(if wet { "address" } else { "Address" }),
            &icons::WEB,
            web,
        ))
        .child(source(
            "home-picture",
            "A picture",
            t(if wet { "drop it here" } else { "Drop here" }),
            &icons::IMAGE,
            choose_picture,
        ))
        .child(source(
            "home-open",
            if wet { "A file" } else { "Open file" },
            t(if wet {
                ".ink .svg .pen"
            } else {
                "Ink, SVG, Pen…"
            }),
            &icons::OPEN,
            files::open,
        ))
        .child(source(
            "home-import",
            "Import",
            t("Figma, SVG, Pen"),
            &icons::IMPORT,
            interchange::open,
        ))
        .child(source(
            "home-paste-html",
            "Paste HTML",
            "",
            &icons::TEXT,
            paste_html::open,
        ))
        .child(source(
            "home-new",
            "New design",
            &shortcut,
            &icons::PLUS,
            tabs::new,
        ));
    let footer = if wet {
        start.sizing.footer()
    } else {
        el().size(WIDTH, FOOT)
            .fill(ink().context.ask)
            .shrink_by(0.)
            .child(
                text(t(sheet.name))
                    .absolute(space::EDGE, 16.)
                    .font(k.ty.ui_medium),
            )
            .child(
                text(format!("{} px", sheet.dimensions()))
                    .absolute(space::EDGE, 37.)
                    .font(k.ty.mono)
                    .color(k.c.text_weak),
            )
            .child(
                Button::new(t("Make this sheet"))
                    .variant(ButtonVariant::Contrast)
                    .on_press(make)
                    .build(k)
                    .key("home-make")
                    .absolute(space::EDGE, 74.)
                    .size(240., 26.),
            )
    };
    let panel = col()
        .key("home-start")
        .size(WIDTH, height)
        .shrink_by(0.)
        .fill(k.c.bg_base)
        .child(header)
        .child(k.scroll_bar(body))
        .child(footer)
        .children((!wet).then(|| {
            el().absolute(0., 0.)
                .size(1., height)
                .fill(k.c.border_muted)
        }));
    if super::placement(s).docked {
        panel
    } else {
        // The modal wing is outside the Home drop target.
        panel.on_drop_files(drop_files)
    }
}
