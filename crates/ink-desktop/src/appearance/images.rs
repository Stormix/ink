//! Image paints: replacing, linking, loading from the web and pasting.
//!
//! The document always holds a copy of the pixels, and only the user replaces it. `watch` looks at
//! linked files inside the design's folder by itself to offer that.
//! A link that leaves the design's folder, also through a symbolic link, or that goes to the web as
//! part of updating everything, needs a confirmation that names it first.

use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use ink_model::{Asset, Command, Document, Fill, ImageFit, Link, Node, Paint, Source};
use rune::{ClipboardContent, El, FileDialogOptions, TextEdit, Tx, row, text, text_input};
use rune_kit::Spinner;
use serde_json::{Value, json};

use super::{
    fetch,
    field::{Field, build, first_paint},
    glyphs,
    handles::Mode,
    paints::{button, change_source, fit_name, handle_toggle, is_narrow, note},
    stack::{Spot, edit_paint},
    watch,
};
use crate::{
    edit, files, icons,
    settings::{t, tn},
    state::{Confirm, Ink, new_id},
    tabs,
    theme::{ink, kit},
    video,
    widgets::{CONTROL, control_inset, mini, pair, select},
};

const KINDS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
/// More than this is refused before it is read.
pub(super) const MOST_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub struct State {
    /// The web address being typed.
    address: Option<TextEdit>,
    /// Loads in progress.
    busy: Vec<Job>,
}

/// The control that shows a load.
#[derive(Clone, Copy, PartialEq)]
enum Control {
    Replace,
    Link,
    Web,
    Update,
}

#[derive(Clone, PartialEq)]
struct Job {
    control: Control,
    tab: u64,
    /// The paint it is for, or `None` for every linked image of the tab.
    paint: Option<(Vec<String>, Spot)>,
}

impl Job {
    fn new(control: Control, target: &Target) -> Self {
        Self {
            control,
            tab: target.tab,
            paint: Some((target.ids.clone(), target.spot)),
        }
    }
}

/// Whether every linked image, or those that changed, are being loaded again.
pub(super) fn is_updating(s: &Ink) -> bool {
    let mut busy = s.ext.appearance.images.busy.iter();
    busy.any(|job| job.control == Control::Update && job.tab == s.tab_id && job.paint.is_none())
}

fn is_loading(s: &Ink, control: Control, spot: Spot) -> bool {
    s.ext.appearance.images.busy.iter().any(|job| {
        job.control == control
            && job.tab == s.tab_id
            && job
                .paint
                .as_ref()
                .is_none_or(|(ids, at)| *ids == s.selection && *at == spot)
    })
}

/// Links that need a yes before they are followed.
pub struct Pending {
    tab: u64,
    links: Vec<(String, Link)>,
    files: Vec<String>,
}

impl Pending {
    pub fn title(&self) -> String {
        if self.files.is_empty() {
            tn(
                self.links.len(),
                "Load {0} web image?",
                "Load {0} web images?",
            )
        } else {
            t("Load images from outside the design’s folder?").to_owned()
        }
    }

    pub fn sources(&self) -> Vec<El> {
        let k = &*kit();
        let mut sites = BTreeMap::new();
        for (_, link) in &self.links {
            if let Link::Web { url } = link {
                *sites.entry(origin(url)).or_insert(0) += 1;
            }
        }
        let label = |name: String| {
            text(name)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap_anywhere()
        };
        let web = sites.into_iter().map(|(site, count)| {
            row()
                .w_full()
                .gap(12.)
                .child(label(site).grow(1.).min_w(0.))
                .child(
                    text(tn(count, "{0} image", "{0} images"))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .shrink_by(0.),
                )
        });
        web.chain(self.files.iter().cloned().map(label)).collect()
    }
}

fn origin(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or_default();
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    format!("{scheme}://{host}").to_ascii_lowercase()
}

/// Which paint a file that is still loading goes to.
#[derive(Clone)]
pub(super) struct Target {
    pub tab: u64,
    base: u64,
    ids: Vec<String>,
    spot: Spot,
}

impl Target {
    pub fn new(s: &mut Ink, spot: Spot) -> Self {
        s.finish_drafts();
        Self {
            tab: s.tab_id,
            base: s.revision(),
            ids: s.selection.clone(),
            spot,
        }
    }
}

pub(super) fn asset(bytes: impl Into<Arc<[u8]>>) -> Result<Asset, String> {
    let data: Arc<[u8]> = bytes.into();
    let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if data.starts_with(&[255, 216, 255]) {
        "image/jpeg"
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        return Err("Ink can use PNG, JPEG and WebP images".into());
    };
    Ok(Asset {
        mime: mime.into(),
        data,
    })
}

pub(super) fn read(path: &Path) -> Result<Asset, String> {
    let about = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !about.is_file() {
        return Err("That is not a file".into());
    }
    if about.len() > MOST_BYTES {
        return Err("The image is larger than 64 MB".into());
    }
    let mut bytes = Vec::with_capacity(about.len() as usize);
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    file.take(MOST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err("The image is larger than 64 MB".into());
    }
    asset(bytes)
}

/// A picture, or a video with its poster.
type Media = (Asset, Option<Asset>);

fn plain(picture: Asset) -> Media {
    (picture, None)
}

/// Puts a picture or video in a paint, in the tab it was chosen in.
fn put(s: &mut Ink, target: &Target, picture: Result<Media, String>, link: Option<Link>) {
    tabs::with(s, target.tab, |s| fill(s, target, picture, link));
}

/// The paint keeps its fit, opacity and blend mode.
fn fill(s: &mut Ink, target: &Target, picture: Result<Media, String>, link: Option<Link>) {
    let (picture, poster) = match picture {
        Ok(picture) => picture,
        Err(error) => return s.fail("The image couldn’t be used", error),
    };
    let id = new_id("asset");
    let poster = poster.map(|poster| (new_id("asset"), poster));
    let source = Source::Image {
        asset: id.clone(),
        fit: ImageFit::Cover,
        crop: None,
        link,
        poster: poster.as_ref().map(|(id, _)| id.clone()),
    };
    let assets = std::iter::once((id, picture)).chain(poster).collect();
    let failure = "The image couldn’t be used";
    put_source(s, target, ["Fill with image", failure], assets, |old| {
        let mut source = source.clone();
        if let (Source::Image { fit, .. }, Source::Image { fit: old, .. }) = (&mut source, old) {
            *fit = *old;
        }
        source
    });
}

/// Puts files in the design, and what shows them in a paint, unless the paint is gone.
pub(super) fn put_source(
    s: &mut Ink,
    target: &Target,
    [label, failure]: [&'static str; 2],
    assets: Vec<(String, Asset)>,
    source: impl Fn(&Source) -> Source,
) {
    s.finish_drafts();
    let paints = edit_paint(s, &target.ids, target.spot, |paint, _| {
        paint.pattern = None;
        paint.source = source(&paint.source);
        true
    });
    if paints.is_empty() {
        return s.fail(failure, "Its layer or fill was removed meanwhile");
    }
    let assets = assets.into_iter();
    let assets = assets.map(|(id, asset)| Command::PutAsset { id, asset });
    s.apply_from(target.base, label, assets.chain(paints).collect());
}

/// Asks for a file and fills with it, as a copy or as a link beside the design.
pub fn choose(s: &mut Ink, spot: Spot, linked: bool, tx: &mut Tx) {
    let folder = folder(s);
    if linked && folder.is_none() {
        return s.fail(
            "Save the design first",
            "A linked image is found relative to the design file",
        );
    }
    let target = Target::new(s, spot);
    let options = FileDialogOptions {
        title: t(if linked {
            "Link image"
        } else {
            "Fill with image or video"
        })
        .into(),
        filters: vec![if linked {
            (t("Images").into(), KINDS.map(String::from).to_vec())
        } else {
            let kinds = files::MEDIA.iter().map(|kind| kind.to_string());
            (t("Images and videos").into(), kinds.collect())
        }],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => return s.fail("The file dialog couldn’t open", error.to_string()),
        };
        let link = if linked {
            let found = folder
                .as_deref()
                .and_then(|folder| files::relative_link(folder, &path));
            let Some(path) = found else {
                return s.fail(
                    "The image can’t be linked",
                    "It has to be on the same drive as the design",
                );
            };
            Some(Link::File { path })
        } else {
            None
        };
        let control = if linked {
            Control::Link
        } else {
            Control::Replace
        };
        load(
            s,
            Job::new(control, &target),
            move || {
                if !linked && files::is_video(&path) {
                    return video::read(&path).map(|clip| (clip.asset, Some(clip.poster)));
                }
                read(&path).map(plain)
            },
            move |s, picture| {
                put(s, &target, picture, link);
            },
        );
    });
}

fn load<T: Send + 'static>(
    s: &mut Ink,
    job: Job,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut Ink, T) + Send + 'static,
) {
    s.ext.appearance.images.busy.push(job.clone());
    s.link.run(work, move |s, result, _| {
        let busy = &mut s.ext.appearance.images.busy;
        if let Some(at) = busy.iter().position(|other| *other == job) {
            busy.swap_remove(at);
        }
        done(s, result);
    });
}

// Links

pub(super) fn folder(s: &Ink) -> Option<PathBuf> {
    let path = std::path::absolute(s.owner.path()?).ok()?;
    path.parent().map(Path::to_owned)
}

/// A linked file on disk.
struct Found {
    path: PathBuf,
    /// Why it needs a yes first: it is outside the design's folder, or only reached through a
    /// symbolic link, which could lead anywhere. Links are read here, never followed.
    outside: Option<String>,
}

fn locate(folder: &Path, link: &str) -> Result<Found, String> {
    let valid = Link::File { path: link.into() };
    valid.validate()?;
    let mut path = folder.to_owned();
    let mut depth = 0i32;
    let mut outside = None;
    for part in link
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
    {
        if part == ".." {
            depth -= 1;
            path.pop();
            if depth < 0 {
                outside.get_or_insert_with(|| link.to_owned());
            }
            continue;
        }
        depth += 1;
        path.push(part);
        let is_link = std::fs::symlink_metadata(&path).is_ok_and(|about| about.is_symlink());
        if is_link && outside.is_none() {
            let to = std::fs::read_link(&path).map(|to| to.display().to_string());
            outside = Some(format!("{link} → {}", to.unwrap_or_else(|_| "?".into())));
        }
    }
    Ok(Found { path, outside })
}

/// The linked images of a document by the asset that holds their copy, with those in overrides and
/// states.
pub(super) fn links(document: &Document) -> Vec<(String, Link)> {
    let mut out = BTreeMap::new();
    let mut take = |paints: &[Paint]| {
        for paint in paints {
            if let Source::Image {
                asset,
                link: Some(link),
                ..
            } = &paint.source
            {
                out.insert(asset.clone(), link.clone());
            }
        }
    };
    for node in document.nodes.values() {
        take(&node.appearance.fills);
        take(&node.appearance.stroke.paints);
        for patch in node.changes() {
            let look = patch.get("appearance");
            let stroke = look.and_then(|look| look.pointer("/stroke/paints"));
            let stacks = [look.and_then(|look| look.get("fills")), stroke];
            for stack in stacks.into_iter().flatten() {
                take(&paints_in(stack));
            }
        }
    }
    out.into_iter().collect()
}

fn paints_in(stack: &Value) -> Vec<Paint> {
    serde_json::from_value(stack.clone()).unwrap_or_default()
}

pub fn loading_images(s: &Ink) -> bool {
    s.ext
        .appearance
        .images
        .busy
        .iter()
        .any(|job| job.tab == s.tab_id)
}

pub fn missing_web_images(s: &Ink) -> Vec<(String, Link)> {
    links(s.full())
        .into_iter()
        .filter(|(id, link)| {
            matches!(link, Link::Web { .. })
                && s.full().assets.get(id).is_some_and(ink_pen::is_placeholder)
        })
        .collect()
}

pub fn review_images(s: &mut Ink) {
    let links = missing_web_images(s);
    if links.is_empty() {
        s.say("Images are up to date", "");
    } else {
        s.confirm = Some(Confirm::LoadImages(Pending {
            tab: s.tab_id,
            links,
            files: vec![],
        }));
    }
}

/// What loading a set of links came to.
#[derive(Default)]
struct Loaded {
    pictures: Vec<(String, Asset)>,
    held: Vec<(String, Link)>,
    files: Vec<String>,
    errors: Vec<String>,
}

fn follow(folder: Option<&Path>, links: Vec<(String, Link)>, agreed: bool, web: bool) -> Loaded {
    let mut out = Loaded::default();
    for (id, link) in links {
        let picture = match &link {
            Link::Web { url } if web || agreed => fetch::image(url)
                .and_then(asset)
                .map_err(|e| (origin(url), t(&e).to_owned())),
            Link::Web { .. } => {
                out.held.push((id, link));
                continue;
            }
            Link::File { path } => {
                let Some(folder) = folder else {
                    out.errors.push(format!("{path}: save the design first"));
                    continue;
                };
                match locate(folder, path) {
                    Ok(Found {
                        outside: Some(name),
                        ..
                    }) if !agreed => {
                        out.files.push(name);
                        out.held.push((id, link));
                        continue;
                    }
                    Ok(found) => read(&found.path).map_err(|e| (path.clone(), e)),
                    Err(error) => Err((path.clone(), error)),
                }
            }
        };
        match picture {
            // A file caught halfway through being written must not replace a good copy.
            Ok(picture) if !ink_scene::is_picture(&picture) => {
                let name = match &link {
                    Link::File { path } => path.clone(),
                    Link::Web { url } => origin(url),
                };
                let error = t("The image is damaged or incomplete");
                out.errors.push(format!("{name}: {error}"));
            }
            Ok(picture) => out.pictures.push((id, picture)),
            Err((name, error)) => out.errors.push(format!("{name}: {error}")),
        }
    }
    out
}

/// Loads links again and swaps their copies. `web` allows web addresses without another question,
/// for a button that sits next to the address.
pub(super) fn reload(
    s: &mut Ink,
    links: Vec<(String, Link)>,
    spot: Option<Spot>,
    agreed: bool,
    web: bool,
) {
    s.finish_drafts();
    let (tab, base, folder) = (s.tab_id, s.revision(), folder(s));
    let job = Job {
        control: Control::Update,
        tab,
        paint: spot.map(|spot| (s.selection.clone(), spot)),
    };
    load(
        s,
        job,
        move || follow(folder.as_deref(), links, agreed, web),
        move |s, loaded| {
            tabs::with(s, tab, |s| refresh(s, base, loaded));
        },
    );
}

fn refresh(s: &mut Ink, base: u64, loaded: Loaded) {
    let assets = &s.full().assets;
    let commands: Vec<Command> = loaded
        .pictures
        .into_iter()
        // An asset that is gone was removed or replaced while this loaded.
        .filter(|(id, new)| assets.get(id).is_some_and(|old| old != new))
        .map(|(id, asset)| Command::PutAsset { id, asset })
        .collect();
    let count = commands.len();
    if !commands.is_empty() && !s.apply_from(base, "Update images", commands) {
        return;
    }
    if let Some(error) = loaded.errors.first() {
        s.fail(
            tn(
                loaded.errors.len(),
                "{0} image failed to load",
                "{0} images failed to load",
            ),
            error,
        );
    } else if loaded.held.is_empty() {
        match count {
            0 => s.say("Images are up to date", ""),
            count => s.say(tn(count, "Updated {0} image", "Updated {0} images"), ""),
        }
    }
    if loaded.held.is_empty() {
        return;
    }
    // The question belongs to the window, so it can't cover another one or another tab.
    if s.confirm.is_none() && !tabs::is_background(s) {
        s.confirm = Some(Confirm::LoadImages(Pending {
            tab: s.tab_id,
            links: loaded.held,
            files: loaded.files,
        }));
    } else {
        s.fail(
            "Some images need your permission",
            "Update linked images again to review them",
        );
    }
}

/// Loads every linked image of the document again.
pub fn update_all(s: &mut Ink) {
    let links = links(s.full());
    if links.is_empty() {
        s.say("Nothing to update", "This document has no linked images");
    } else {
        reload(s, links, None, false, false);
    }
}

/// Follows links the user agreed to.
pub fn load_pending(s: &mut Ink, pending: Pending) {
    if s.tab_id == pending.tab {
        s.say(
            tn(
                pending.links.len(),
                "Loading {0} image…",
                "Loading {0} images…",
            ),
            "",
        );
        reload(s, pending.links, None, true, true);
    }
}

fn load_address(s: &mut Ink, spot: Spot) {
    let Some(edit) = &s.ext.appearance.images.address else {
        return;
    };
    let typed = edit.text.trim();
    let url = if typed.contains("://") {
        typed.to_owned()
    } else {
        format!("https://{typed}")
    };
    let link = Link::Web { url: url.clone() };
    if typed.is_empty() || link.validate().is_err() {
        return s.fail(
            "That address can’t be used",
            "Type an http or https address",
        );
    }
    let target = Target::new(s, spot);
    s.ext.appearance.images.address = None;
    load(
        s,
        Job::new(Control::Web, &target),
        move || fetch::image(&url).and_then(asset).map(plain),
        move |s, picture| put(s, &target, picture, Some(link)),
    );
}

// Clipboard

/// Places an image from the clipboard on the canvas. False when it holds none.
pub fn take_pixels(s: &mut Ink, content: &ClipboardContent) -> bool {
    let at = s.view.to_world(s.view.size.map(|side| side / 2.));
    if let Some(image) = content.image() {
        let picture = match asset(image.png()) {
            Ok(picture) => picture,
            Err(error) => {
                s.fail("The image couldn’t be pasted", error);
                return true;
            }
        };
        let (width, height) = (image.size().0 as f32, image.size().1 as f32);
        let id = new_id("asset");
        let node = Node {
            id: new_id("image"),
            name: t("Image").into(),
            x: (at.x - width / 2.).round(),
            y: (at.y - height / 2.).round(),
            width,
            height,
            fill: Some(Fill::Image {
                asset: id.clone(),
                fit: ImageFit::Cover,
            }),
            ..Node::default()
        };
        edit::create(s, node, vec![(id, picture)]);
        return true;
    }
    let is_media = |path: &&PathBuf| files::is_media(path);
    let files: Vec<PathBuf> = content.files().iter().filter(is_media).cloned().collect();
    if files.is_empty() {
        return false;
    }
    crate::files::drop(s, &files, at);
    true
}

fn paste_into(s: &mut Ink, spot: Spot, tx: &mut Tx) {
    let target = Target::new(s, spot);
    tx.read_clipboard(
        move |s: &mut Ink, content: &ClipboardContent, _| match content.image() {
            Some(image) => put(s, &target, asset(image.png()).map(plain), None),
            None => s.say("There is no image to paste", "Copy an image first"),
        },
    );
}

// Inspector

pub fn settings(
    s: &Ink,
    layer: &mut Vec<El>,
    spot: Spot,
    fit: ImageFit,
    cropped: bool,
    asset: &str,
    link: Option<&Link>,
) -> Vec<El> {
    let k = &*kit();
    let state = &s.ext.appearance.images;
    let fits = select(
        s,
        layer,
        "image-fit",
        "Fit",
        &[
            ("cover", "Cover"),
            ("contain", "Contain"),
            ("stretch", "Stretch"),
        ],
        Some(fit_name(fit)),
        move |s, name, _| {
            let new = serde_json::from_value(json!(name)).unwrap_or_default();
            change_source(s, spot, |source, _| match source {
                Source::Image { fit, .. } => {
                    *fit = new;
                    true
                }
                _ => false,
            });
        },
    );
    let narrow = is_narrow();
    let scale = build(s, Field::CropScale(spot), "%", "Picture size");
    let mut tools = row()
        .gap(4.)
        .items_center()
        .child(if narrow {
            scale.grow(1.).min_w(0.)
        } else {
            scale.w(74.)
        })
        .child(handle_toggle(s, spot, Mode::Crop, "Crop on the canvas"));
    if cropped {
        tools = tools.child(mini(
            "crop-reset".into(),
            &icons::UNDO,
            "Show the whole picture",
            move |s, _| {
                change_source(s, spot, |source, _| match source {
                    Source::Image { crop, .. } => crop.take().is_some(),
                    _ => false,
                });
            },
        ));
    }
    let mut out = if narrow {
        vec![fits, tools]
    } else {
        vec![
            row()
                .gap(4.)
                .items_center()
                .child(fits.grow(1.).min_w(0.))
                .child(tools),
        ]
    };

    if let Some(link) = link {
        let name = match link {
            Link::File { path } => path,
            Link::Web { url } => url,
        };
        out.push(
            row()
                .gap(4.)
                .items_center()
                .child(
                    text(name.as_str())
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate_middle()
                        .grow(1.)
                        .min_w(0.)
                        .help(name.as_str()),
                )
                .child(update_button(is_loading(s, Control::Update, spot), spot))
                .child(mini(
                    "link-remove".into(),
                    &icons::CLOSE,
                    "Keep the copy and forget the link",
                    move |s, _| {
                        change_source(s, spot, |source, _| match source {
                            Source::Image { link, .. } => link.take().is_some(),
                            _ => false,
                        });
                    },
                )),
        );
        if watch::is_changed(s, asset) {
            out.push(
                row()
                    .key("image-changed")
                    .gap(6.)
                    .items_center()
                    .role("status")
                    .child(
                        note(t("The file changed since this copy was made"))
                            .grow(1.)
                            .min_w(0.),
                    )
                    .child(loader(
                        "image-refresh",
                        "Refresh",
                        is_loading(s, Control::Update, spot),
                        move |s, _| update(s, spot),
                    )),
            );
        }
    }
    out.push(pair(
        loader(
            "image-replace",
            "Replace…",
            is_loading(s, Control::Replace, spot),
            move |s, tx| choose(s, spot, false, tx),
        ),
        loader(
            "image-link",
            "Link file…",
            is_loading(s, Control::Link, spot),
            move |s, tx| choose(s, spot, true, tx),
        ),
    ));
    out.push(pair(
        loader(
            "image-web",
            "From web…",
            is_loading(s, Control::Web, spot),
            |s, tx| {
                let address = &mut s.ext.appearance.images.address;
                if address.take().is_none() {
                    *address = Some(TextEdit::new(""));
                    tx.focus("image-address", false);
                }
            },
        ),
        button("image-paste", "Paste", move |s, tx| paste_into(s, spot, tx)),
    ));
    if let Some(edit) = &state.address {
        out.push(address(edit, spot));
    }
    out
}

/// A button that says when what it started is loading. It can still be pressed, and its tooltip
/// keeps its name.
pub(super) fn loader(
    key: &str,
    label: &str,
    loading: bool,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    if loading {
        button(key, "Loading…", press).help(t(label)).busy(true)
    } else {
        button(key, label, press)
    }
}

fn update_button(loading: bool, spot: Spot) -> El {
    const LABEL: &str = "Load the image again";
    let press = move |s: &mut Ink, _: &mut Tx| update(s, spot);
    if !loading {
        return mini("link-update".into(), &glyphs::TURN, LABEL, press);
    }
    let k = &*kit();
    k.interactive(
        row()
            .key("link-update")
            .size(22., 22.)
            .center()
            .radius(k.radius.sm)
            .role("button")
            .label(t(LABEL))
            .help(t("Loading…")),
    )
    .keyboard_focus_only()
    .busy(true)
    .on_press(press)
    .child(
        Spinner::new()
            .size(14.)
            .color(k.c.icon_muted)
            .essential(true)
            .build(k)
            .a11y_hidden(),
    )
}

/// Loads the picture of one paint again. Its web address is on screen, so that needs no question.
fn update(s: &mut Ink, spot: Spot) {
    if let Some(Source::Image {
        asset,
        link: Some(link),
        ..
    }) = first_paint(s, spot).map(|paint| paint.source)
    {
        reload(s, vec![(asset, link)], Some(spot), false, true);
    }
}

fn address(edit: &TextEdit, spot: Spot) -> El {
    let k = &*kit();
    let input = text_input(edit, k.ty.ui)
        .key("image-address")
        .single_line()
        .grow(1.)
        .min_w(0.)
        .px(control_inset())
        .color(k.c.text_base)
        .placeholder("https://", k.c.text_faint)
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .label(t("Image address"))
        .on_edit(|s: &mut Ink| {
            s.ext
                .appearance
                .images
                .address
                .get_or_insert_with(|| TextEdit::new(""))
        })
        .on_submit(move |s: &mut Ink, tx| {
            load_address(s, spot);
            tx.blur();
        });
    row()
        .key("image-address-row")
        .gap(4.)
        .items_center()
        .child(
            row()
                .h(CONTROL)
                .grow(1.)
                .min_w(0.)
                .items_center()
                .radius(k.radius.sm)
                .fill(ink().field)
                .focus_within_ring(1., 0., k.c.border_focus)
                .child(input),
        )
        .child(button("image-address-load", "Load", move |s, _| {
            load_address(s, spot);
        }))
}
