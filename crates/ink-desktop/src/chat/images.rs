//! Images and other files pasted, dropped or picked for a message. They belong to the draft, never
//! to the design.

use std::{ops::Range, path::PathBuf, sync::Arc};

use ink_provider::{Driver, MOST_PICTURES, Picture};
use rune::{
    ClipboardContent, Cursor, El, FileDialogOptions, Icon, Image, ImageLimits, Link, PillStyle,
    Span, SurfaceFit, TextEdit, TextStyle, Tx, col, el, rich, row, text,
};

use super::{
    COMPOSER, Chat, Thread, clipboard, links, next_id,
    reading::{self, Contents},
    sources, viewer,
};
use crate::{
    icons,
    icons::icon,
    settings::{t, tf, tn},
    state::Ink,
    tabs,
    theme::kit,
    widgets::keyboard_button,
};

/// The longest side of a preview, large enough for the one in the conversation.
const PREVIEW: f32 = 320.;
const GAP: f32 = 6.;
/// A whole web page is taller than what is read without asking for it.
pub(super) const LIMITS: ImageLimits = ImageLimits::new()
    .with_max_source_side(100_000)
    .with_max_source_pixels(100_000_000)
    .with_max_source_alloc(400_000_000);

#[derive(Clone)]
pub(super) struct Attached {
    pub id: u64,
    /// Unique in its conversation, so the text can say which file it means.
    pub name: String,
    /// An SVG has a picture and its source.
    pub shown: Option<Shown>,
    pub source: Option<Arc<str>>,
}

#[derive(Clone)]
pub(super) struct Shown {
    pub picture: Picture,
    pub preview: Image,
}

/// The most files of any kind in one message.
const MOST_FILES: usize = 12;
const TOKEN: &str = "image/";
const SOURCE_TOKEN: &str = "file/";

/// Whether a pill in the text names an image or another file.
pub(super) fn is_token(token: &str) -> bool {
    token.starts_with(TOKEN) || token.starts_with(SOURCE_TOKEN)
}

pub(super) fn glyph(token: &str) -> &'static Icon {
    if token.starts_with(SOURCE_TOKEN) {
        &icons::CODE
    } else {
        &icons::IMAGE
    }
}

impl Attached {
    pub(super) fn token(&self) -> String {
        let kind = if self.shown.is_some() {
            TOKEN
        } else {
            SOURCE_TOKEN
        };
        format!("{kind}{}", self.id)
    }
}

pub(super) fn pictures(files: &[Attached]) -> Vec<Picture> {
    let shown = files.iter().filter_map(|file| file.shown.as_ref());
    shown.map(|shown| shown.picture.clone()).collect()
}

fn file_limit() -> String {
    tf(
        "A message can have up to {0} files",
        &[&MOST_FILES.to_string()],
    )
}

pub(super) fn image_limit() -> String {
    tf(
        "A message can have up to {0} images",
        &[&MOST_PICTURES.to_string()],
    )
}

fn picture_count(files: &[Attached]) -> usize {
    files.iter().filter(|file| file.shown.is_some()).count()
}

pub(super) fn full(files: &[Attached], file: &Attached) -> Option<String> {
    if files.len() >= MOST_FILES {
        return Some(file_limit());
    }
    (file.shown.is_some() && picture_count(files) >= MOST_PICTURES).then(image_limit)
}

fn text_bytes(files: &[Attached]) -> usize {
    files
        .iter()
        .filter_map(|file| file.source.as_ref())
        .map(|source| source.len())
        .sum()
}

pub(super) fn fits(files: &[Attached], driver: Driver) -> bool {
    text_bytes(files) <= sources::room(driver == Driver::T3)
}

/// Opens the image that a pill names. False leaves the click to the text field.
pub(super) fn view(s: &mut Ink, token: &str) -> bool {
    let Some(id) = token.strip_prefix(TOKEN).and_then(|id| id.parse().ok()) else {
        return false;
    };
    viewer::open(s, id);
    s.chat.is_viewing()
}

/// Where the text names files.
pub(super) fn named(draft: &TextEdit) -> impl Iterator<Item = Range<usize>> + '_ {
    let pills = draft.pills().filter(|(_, token)| is_token(token));
    pills.map(|(range, _)| range)
}

/// Whether the text says something besides the names of files.
pub(super) fn has_words(draft: &TextEdit) -> bool {
    let mut at = 0;
    for range in named(draft) {
        if !draft.text[at..range.start].trim().is_empty() {
            return true;
        }
        at = range.end;
    }
    !draft.text[at..].trim().is_empty()
}

/// Tells the agent which file each name in the message means, with the text of the ones that have it.
pub(super) fn legend(files: &[Attached], driver: Driver) -> String {
    let sources: Vec<_> = files
        .iter()
        .filter_map(|file| Some((file.name.as_str(), file.source.as_deref()?)))
        .collect();
    let mut legend = image_legend(files, driver);
    if files
        .iter()
        .any(|f| f.shown.is_some() && f.source.is_some())
    {
        legend.push_str(" The picture of an SVG shows it on a plain background that isn’t part of it. Its source follows.");
    }
    legend.push_str(&sources::note(&sources));
    legend
}

fn image_legend(files: &[Attached], driver: Driver) -> String {
    let images: Vec<_> = files.iter().filter(|file| file.shown.is_some()).collect();
    if images.is_empty() {
        return String::new();
    }
    let names: Vec<_> = images.iter().map(|image| &image.name).collect();
    let names = serde_json::json!(names);
    let mut legend = format!(
        "\n\nAttached images (data), named in the order they were sent: {names}. These names in the message refer to those images."
    );
    let parts = ink_provider::parts(driver, &pictures(files));
    for (image, parts) in images.iter().zip(parts).filter(|(_, parts)| *parts > 1) {
        let name = serde_json::json!(image.name);
        legend.push_str(&format!(
            " {name} is one tall image that arrives as {parts} images in a row, its parts from top to bottom. Each part repeats a little of the one before it."
        ));
    }
    legend
}

/// Takes the files or the image on the clipboard. False leaves the paste to the text field.
pub(super) fn paste(s: &mut Ink, content: &ClipboardContent, _: &mut Tx) -> bool {
    let files = content.files().to_vec();
    let names: Vec<_> = content
        .files()
        .iter()
        .flat_map(|path| [path.file_name(), Some(path.as_os_str())])
        .flatten()
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    // The image beside files is only their icon.
    let image = content.image().filter(|_| content.files().is_empty());
    if (files.is_empty() && image.is_none())
        || !clipboard::is_image(content.text(), content.html(), &names)
    {
        return false;
    }
    let Some(thread) = s.chat.threads.first().map(|thread| thread.id) else {
        return false;
    };
    if files.is_empty() {
        let data = image.map(|image| (None, Ok(Contents::picture(image.png()))));
        add(s, thread, data.into_iter().collect());
    } else {
        read(s, thread, files);
    }
    true
}

/// Lets files be dropped anywhere on the chat. One that it can't read says why.
pub(super) fn target(chat: El) -> El {
    chat.on_drop_files(|s: &mut Ink, files, tx| {
        s.chat.dropping = false;
        attach(s, files.to_vec(), tx);
    })
    .on_drop_hover(|s: &mut Ink, over, _| s.chat.dropping = over)
}

pub(super) fn choose(s: &mut Ink, tx: &mut Tx) {
    s.chat.dismiss_menus();
    let options = FileDialogOptions {
        title: t("Add files").into(),
        ..FileDialogOptions::default()
    };
    tx.open_files(options, |s: &mut Ink, answer, tx| match answer {
        Ok(files) => attach(s, files.unwrap_or_default(), tx),
        Err(error) => s.fail("The file dialog couldn’t open", error.to_string()),
    });
}

/// Sending or queuing replaces the draft even when the conversation stays open.
pub fn add_picture(s: &mut Ink, draft: u64, name: String, file: Vec<u8>) {
    if let Some(thread) = s
        .chat
        .threads
        .iter()
        .find(|t| t.mentions.capture_id == Some(draft))
    {
        add(
            s,
            thread.id,
            vec![(Some(name), Ok(Contents::picture(file)))],
        );
    } else {
        s.say(
            t("The draft changed"),
            t("Capture the page again to add it to a new message."),
        );
    }
}

fn attach(s: &mut Ink, files: Vec<PathBuf>, tx: &mut Tx) {
    let Some(thread) = s.chat.threads.first().map(|thread| thread.id) else {
        return;
    };
    if !files.is_empty() {
        read(s, thread, files);
    }
    tx.focus(COMPOSER, false);
}

/// Reads files away from the UI thread. The draft may be in another tab by then.
fn read(s: &mut Ink, thread: u64, files: Vec<PathBuf>) {
    let Some(draft) = s.chat.threads.iter().find(|t| t.id == thread) else {
        return;
    };
    let attached = &draft.mentions.images;
    let mut slots = MOST_FILES.saturating_sub(attached.len());
    let mut pictures = MOST_PICTURES.saturating_sub(picture_count(attached));
    let mut bytes =
        sources::room(draft.provider.driver == Driver::T3).saturating_sub(text_bytes(attached));
    let tab = s.tab_id;
    s.link.run(
        move || {
            let mut found = Vec::new();
            for path in files {
                if slots == 0 {
                    found.push((None, Err(file_limit())));
                    break;
                }
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned());
                let contents = reading::read(&path, bytes, pictures > 0);
                if let Ok(file) = &contents {
                    slots -= 1;
                    pictures -= usize::from(file.picture.is_some());
                    bytes -= file.source.as_ref().map_or(0, |source| source.len());
                }
                found.push((name, contents));
            }
            found
        },
        move |s, files, _| {
            tabs::with(s, tab, |s| add(s, thread, files));
        },
    );
}

/// What to attach, with the name of its file, if it has one.
type Found = (Option<String>, Result<Contents, String>);

fn add(s: &mut Ink, thread: u64, files: Vec<Found>) {
    let mut problems = Vec::new();
    for (name, contents) in files {
        let attached = contents.and_then(|Contents { picture, source }| {
            let shown = picture.map(|data| show(s, data)).transpose()?;
            Ok((shown, source))
        });
        let (shown, source) = match attached {
            Ok(attached) => attached,
            Err(error) => {
                problems.push(match name {
                    Some(name) => tf("{0} — {1}", &[&name, &error]),
                    None => error,
                });
                continue;
            }
        };
        let Some(thread) = s.chat.threads.iter_mut().find(|t| t.id == thread) else {
            return;
        };
        let file = Attached {
            id: next_id(),
            name: clipboard::name(name.as_deref(), &thread.image_names()),
            shown,
            source,
        };
        if let Some(full) = full(&thread.mentions.images, &file) {
            problems.push(full);
            continue;
        }
        // The user can change the draft or provider while files are being read.
        let bytes =
            text_bytes(&thread.mentions.images) + file.source.as_ref().map_or(0, |s| s.len());
        if bytes > sources::room(thread.provider.driver == Driver::T3) {
            problems.push(tf("{0} has too much text for this message", &[&file.name]));
            continue;
        }
        thread.attach(file);
    }
    if !problems.is_empty() {
        let title = if problems.len() == 1 {
            t("The file couldn’t be added")
        } else {
            t("Some files couldn’t be added")
        };
        if problems.len() > 4 {
            let more = problems.len() - 3;
            problems.truncate(3);
            problems.push(tf("And {0} more files", &[&more.to_string()]));
        }
        s.fail(title, problems.join("\n"));
    }
}

fn show(s: &mut Ink, data: Arc<[u8]>) -> Result<Shown, String> {
    let picture = Picture::new(data).map_err(|error| error.to_string())?;
    let (width, height) = picture.size();
    // A tile shows only the top of a long image, which then has to be sharp enough.
    let longest = 60. * width.max(height) as f32 / width.min(height).max(1) as f32;
    let preview = s.chat.images(&s.link).load_scaled_with_limits(
        picture.data().clone(),
        longest.clamp(PREVIEW, 4. * PREVIEW),
        2.,
        LIMITS,
    );
    Ok(Shown { picture, preview })
}

pub(super) fn count(files: &[Attached]) -> String {
    if files.iter().all(|file| file.shown.is_some()) {
        tn(files.len(), "{0} image", "{0} images")
    } else {
        tn(files.len(), "{0} file", "{0} files")
    }
}

/// Where a sent message names a file, and the icon of that name.
pub(super) type Name = (Range<usize>, &'static Icon);

/// A sent message with the names of its files marked as they were in the draft.
pub(super) fn words(prompt: &str, names: &[Name]) -> El {
    let style = pill();
    let links = links::find(prompt);
    let spans = links.iter().map(|range| Span {
        color: Some(kit().c.text_accent),
        ..Span::new(range.start, range.end)
    });
    let mut words = rich(prompt, spans.collect()).pills(
        names
            .iter()
            .map(|(r, glyph)| (r.clone(), style.icon(glyph))),
    );
    for range in links {
        let url = prompt[range.clone()].to_owned();
        words = words.link(Link::new(range, url));
    }
    words.on_link(|s: &mut Ink, url, tx| crate::browser::panel::follow(s, url, tx))
}

/// How the message box and a sent message mark a name.
pub(super) fn pill() -> PillStyle {
    let k = &*kit();
    PillStyle::default()
        .bg(k.c.layer_02)
        .fg(k.c.text_base)
        .radius(k.radius.xs)
        .pad_x(6.)
}

/// Tiles in as many rows as they need.
fn tiles(tiles: Vec<El>, size: f32, width: f32) -> El {
    let across = (((width + GAP) / (size + GAP)) as usize).max(1);
    let mut rows = col().gap(GAP);
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        rows = rows.child(row().gap(GAP).children(tiles.by_ref().take(across)));
    }
    rows
}

/// A file without a picture shows its kind, clear of the button that removes it.
fn source_tile(file: &Attached, [w, h]: [f32; 2]) -> El {
    let k = &*kit();
    let small = h < 60.;
    let edge = if small { 7. } else { 10. };
    let label = TextStyle {
        size: 10.,
        ..k.ty.small_medium
    };
    col()
        .size(w, h)
        .px(edge)
        .pt(edge)
        .pb(edge - 2.)
        .items_start()
        .radius(k.radius.md)
        .fill(k.c.layer_03)
        .border(1., k.c.border_base)
        .role("img")
        .label(&file.name)
        .help(&file.name)
        .child(icon(&icons::CODE, if small { 16. } else { 20. }).color(k.c.icon_base))
        .child(el().grow(1.))
        .child(
            text(sources::kind(&file.name))
                .font(label.lh(13.))
                .color(k.c.text_muted),
        )
}

fn tile(image: &Attached, size: [f32; 2]) -> El {
    let Some(Shown { picture, preview }) = &image.shown else {
        return source_tile(image, size);
    };
    let k = &*kit();
    let id = image.id;
    let [w, h] = size;
    // The outline goes over the picture, so a white one keeps its edge.
    let outline = el()
        .size(w, h)
        .radius(k.radius.md)
        .border(1., k.c.border_base);
    let mut tile = el().size(w, h);
    let (width, height) = picture.size();
    let long = w * height as f32 / width.max(1) as f32;
    tile = if long > h * 2. {
        // The top of a web page says more than its middle.
        tile.clip_rounded(k.radius.md).child(
            el().absolute(0., 0.)
                .size(w, long)
                .pixels_fit(preview.pixels(), SurfaceFit::Stretch),
        )
    } else {
        tile.radius(k.radius.md)
            .pixels_fit(preview.pixels(), SurfaceFit::Fill)
    };
    tile.child(
        k.interactive(outline)
            .key(format!("chat/image-view/{id}"))
            .role("button")
            .label(tf("View {0}", &[&image.name]))
            .help(&image.name)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut Ink| viewer::open(s, id)),
    )
}

/// The files of a draft, each with a button that takes it out.
pub(super) fn strip(images: &[Attached], width: f32, short: bool) -> Option<El> {
    if images.is_empty() {
        return None;
    }
    let k = &*kit();
    let max_label = (width - 52.).clamp(36., if short { 72. } else { 120. });
    let each = images.iter().map(|image| {
        let id = image.id;
        let body = row()
            .h(22.)
            .items_center()
            .pl(4.)
            .pr(6.)
            .gap(4.)
            .help(&image.name)
            .help_anchor("chat/composer")
            .help_above();
        let body = if let Some(shown) = &image.shown {
            keyboard_button(k.interactive(body))
                .key(format!("chat/image-view/{id}"))
                .role("button")
                .label(tf("View {0}", &[&image.name]))
                .on_press(move |s: &mut Ink| viewer::open(s, id))
                .child(
                    el().size(16., 16.)
                        .pixels_fit(shown.preview.pixels(), SurfaceFit::Fit),
                )
        } else {
            body.child(
                el().size(16., 16.)
                    .center()
                    .child(icon(&tabs::FILE, 12.).color(k.c.text_base)),
            )
        };
        let remove = keyboard_button(k.interactive(row().size(22., 22.).center()))
            .key(format!("chat/image-remove/{id}"))
            .role("button")
            .label(tf("Remove {0}", &[&image.name]))
            .help(t("Remove file"))
            .help_anchor("chat/composer")
            .help_above()
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.chat.remove_image(id);
                tx.focus(COMPOSER, false);
            })
            .child(icon(&icons::CLOSE, 12.).color(k.c.icon_muted));
        row()
            .key(format!("chat/image/{id}"))
            .shrink_by(0.)
            .fill(k.c.layer_02)
            .child(body.child(text(&image.name).font(k.ty.ui).max_w(max_label).truncate()))
            .child(remove)
    });
    Some(
        row()
            .key("chat/images")
            .w_full()
            .h(22.)
            .scroll_x()
            .scroll_x_wheel(true)
            .scroll_edge_fade(6.)
            .child(row().gap(GAP).children(each)),
    )
}

/// The files of a sent message. One image alone keeps its shape.
pub(super) fn sent(images: &[Attached], width: f32) -> Option<El> {
    match images {
        [] => None,
        [
            image @ Attached {
                shown: Some(shown), ..
            },
        ] => {
            let [w, h] = shown.preview.intrinsic_size().unwrap_or([4., 3.]);
            let scale = (width.min(220.) / w).min(160. / h);
            // A very long image is cropped instead of shrinking to a line.
            let size = [w, h].map(|side| (side * scale).max(48.));
            Some(tile(image, size))
        }
        _ => {
            let size = 81.;
            let each = images.iter().map(|image| tile(image, [size, size]));
            Some(tiles(each.collect(), size, width))
        }
    }
}

impl Thread {
    /// The names this conversation already uses.
    fn image_names(&self) -> Vec<&str> {
        let queued = self.queued.iter().map(|item| &item.mentions);
        let drafts = queued.chain([&self.mentions]);
        let drafts = drafts.flat_map(|draft| draft.images.iter().chain(&draft.removed));
        let sent = self.turns.iter().flat_map(|turn| &turn.images);
        drafts
            .chain(sent)
            .map(|image| image.name.as_str())
            .collect()
    }

    /// Adds a file and names it at the caret. The name can be deleted without the file.
    fn attach(&mut self, image: Attached) {
        if !self.draft.is_composing() {
            self.draft.undo_group(|edit| {
                let (_, at) = edit.range();
                edit.set_caret(at);
                if edit.text[..at].ends_with(|c: char| !c.is_whitespace()) {
                    edit.insert(" ");
                }
                edit.insert_pill(image.token(), &image.name);
                let (_, at) = edit.range();
                if edit.text[at..].starts_with(char::is_whitespace) {
                    edit.set_caret(at + 1);
                } else {
                    edit.insert(" ");
                }
            });
        }
        self.mentions.images.push(image);
    }

    /// Whether there is something to send.
    pub(super) fn has_message(&self) -> bool {
        !self.draft.text.trim().is_empty() || !self.mentions.images.is_empty()
    }

    /// Whether anything at all would be lost with this draft.
    pub(super) fn has_draft(&self) -> bool {
        !self.draft.text.is_empty() || !self.mentions.images.is_empty()
    }
}

impl Chat {
    pub(super) fn remove_image(&mut self, id: u64) {
        let thread = self.active();
        let images = &mut thread.mentions.images;
        let Some(index) = images.iter().position(|image| image.id == id) else {
            return;
        };
        let image = images.remove(index);
        let token = image.token();
        let pills = thread.draft.pills().filter(|(_, other)| *other == token);
        let ranges: Vec<_> = pills.map(|(range, _)| range).collect();
        if !ranges.is_empty() {
            thread.draft.undo_group(|edit| {
                let (mut from, mut to) = edit.range();
                for Range { start, end } in ranges.into_iter().rev() {
                    let end = end + usize::from(edit.text[end..].starts_with(' '));
                    edit.set_selection(start, end);
                    edit.insert("");
                    for at in [&mut from, &mut to] {
                        *at -= end.min(*at) - start.min(*at);
                    }
                }
                edit.set_selection(from, to);
            });
        }
        thread.mentions.removed.push(image);
    }
}
