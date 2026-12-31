use crate::wet::Pours;
use ink_scene::{CodeStyle, PictureStep, film::FilmFormat};
use rune::{Color, El, Pixels, ScrollSpec, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize, Menu, MenuItem, Placement};

use super::{
    Background, Format, ImagePreview, ImageStatus, ImageStep, LISTED, SCALES, cancel_image, code,
    image_preview, image_status, motion, panel, running,
};
use crate::{
    icons::{self, icon},
    settings::{self, Action, t, tf, tn},
    state::{Ink, Open},
    theme::{
        ink, kit, menu_kit,
        space::{EDGE, HAIR, REGULAR, ROW},
    },
    widgets::{keyboard_button, select_trigger},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Output {
    Image,
    Motion,
    Code(CodeStyle),
    Clickable,
    Effect,
}

impl Output {
    fn name(self, s: &Ink) -> &'static str {
        match self {
            Self::Image => s.ext.exports.format.name(),
            Self::Motion => s.ext.exports.motion.format.name(),
            Self::Code(style) => code::name(style),
            Self::Clickable => "Clickable HTML",
            Self::Effect => "Effect code",
        }
    }

    pub(super) fn action(self) -> &'static Action {
        let id = match self {
            Self::Image => "export",
            Self::Motion => "export-motion",
            Self::Code(CodeStyle::Css) => "export-code-css",
            Self::Code(CodeStyle::Tailwind) => "export-code-tailwind",
            Self::Clickable => "export-clickable",
            Self::Effect => "export-effect",
        };
        Action::find(id).expect("registered export action")
    }
}

fn popup(s: &Ink, key: &'static str, label: &str, trigger: El, width: f32) -> Menu {
    let locked = running(s) && key != "copy-as";
    let open = !locked && s.open == Some(Open::Select(key));
    Menu::new(format!("menu/{key}"))
        .label(label)
        .placement(Placement::TopEnd)
        .min_width(width)
        .trigger(trigger.key(key).label(label).help(label).disabled(locked))
        .open(open)
        .on_toggle(move |s: &mut Ink| s.open = (!locked && !open).then_some(Open::Select(key)))
        .on_close(|s: &mut Ink| s.open = None)
}

fn choice(label: &str, selected: bool, choose: impl Fn(&mut Ink) + 'static) -> MenuItem {
    MenuItem::new(label)
        .checked(selected)
        .on_select(move |s: &mut Ink| {
            s.open = None;
            if !running(s) && !selected {
                s.ext.exports.last = None;
                choose(s);
            }
        })
}

fn field(label: &str, value: &str) -> El {
    select_trigger(label, value)
        .h(REGULAR)
        .pl(ROW)
        .pr(ROW)
        .gap(HAIR)
        .min_w(0.)
}

fn format_menu(s: &Ink, layer: &mut Vec<El>) -> El {
    let state = &s.ext.exports;
    let current = state.output;
    let shown = current.name(s);
    let mut menu = popup(
        s,
        "export-format",
        &tf("Format, {0}", &[shown]),
        field("", shown),
        214.,
    );
    for format in Format::ALL {
        let selected = current == Output::Image && format == state.format;
        menu = menu.item(choice(format.name(), selected, move |s| {
            s.ext.exports.output = Output::Image;
            s.ext.exports.format = format;
        }));
    }
    menu = menu.separator();
    for format in FilmFormat::ALL {
        let selected = current == Output::Motion && format == state.motion.format;
        menu = menu.item(choice(format.name(), selected, move |s| {
            s.ext.exports.output = Output::Motion;
            s.ext.exports.motion.format = format;
        }));
    }
    menu = menu.separator();
    for to in [
        Output::Code(CodeStyle::Css),
        Output::Code(CodeStyle::Tailwind),
        Output::Clickable,
        Output::Effect,
    ] {
        menu = menu.item(choice(to.name(s), current == to, move |s| {
            s.ext.exports.output = to
        }));
    }
    menu.separator()
        .item(choice(t("Batch export"), false, super::batch::open))
        .pour_up(&menu_kit(), layer)
        .grow(1.)
        .min_w(0.)
}

fn scale_menu(s: &Ink, layer: &mut Vec<El>, narrow: bool) -> El {
    let scale = s.ext.exports.scale;
    let value = format!("{scale}×");
    let mut menu = popup(
        s,
        "export-scale",
        &tf("Image scale, {0}", &[&value]),
        field("", &value),
        116.,
    )
    .placement(Placement::TopStart);
    for to in SCALES {
        menu = menu.item(choice(&format!("{to}×"), scale == to, move |s| {
            s.ext.exports.scale = to
        }));
    }
    menu.pour_up(&menu_kit(), layer)
        .w(if narrow && scale != 0.5 { 51. } else { 65. })
        .shrink_by(0.)
}

fn background_menu(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = kit();
    let current = s.ext.exports.background;
    let swatch = match current {
        Background::Black => el().fill(k.c.black),
        Background::White => el().fill(k.c.white),
        Background::Clear => {
            let square = |i: usize| {
                let color = if (i / 4 + i % 4) % 2 == 0 {
                    k.c.icon_muted
                } else {
                    k.c.border_strong
                };
                el().absolute((i % 4) as f32 * 4., (i / 4) as f32 * 4.)
                    .size(4., 4.)
                    .fill(color)
            };
            el().children((0..16).map(square))
        }
    };
    let trigger =
        keyboard_button(k.interactive(row().size(REGULAR, REGULAR).center().fill(ink().field)))
            .hover(ink().context.field_hover)
            .child(swatch.size(16., 16.));
    let label = tf("Background, {0}", &[t(current.name())]);
    let mut menu = popup(s, "export-background", &label, trigger, 138.);
    for to in Background::ALL {
        menu = menu.item(choice(t(to.name()), current == to, move |s| {
            s.ext.exports.background = to
        }));
    }
    menu.pour_up(&menu_kit(), layer).shrink_by(0.)
}

fn motion_parameter(s: &Ink, layer: &mut Vec<El>, duration: bool) -> El {
    let state = &s.ext.exports.motion;
    let (key, label, index, options) = if duration {
        let seconds = motion::LENGTHS.map(|n| tf("{0} s", &[&n.to_string()]));
        let labels = std::iter::once(t("Loop").to_owned())
            .chain(seconds)
            .collect::<Vec<_>>();
        ("export-motion-length", "Length", state.length, labels)
    } else {
        let labels = motion::rates(state.format).map(|fps| tf("{0} fps", &[&fps.to_string()]));
        (
            "export-motion-rate",
            "Frames per second",
            state.rate,
            Vec::from(labels),
        )
    };
    let value = &options[index];
    let trigger = field(if duration { t(label) } else { "" }, value);
    let mut menu = popup(s, key, &format!("{} {value}", t(label)), trigger, 128.);
    for (i, label) in options.iter().enumerate() {
        menu = menu.item(choice(label, index == i, move |s| {
            let state = &mut s.ext.exports.motion;
            if duration {
                state.length = i
            } else {
                state.rate = i
            }
        }));
    }
    menu.pour_up(&menu_kit(), layer).min_w(0.).grow(1.)
}

fn copies(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = kit();
    let trigger = keyboard_button(k.interactive(row().size(REGULAR, REGULAR).center()))
        .child(icon(&icons::COPY, 14.).color(k.c.icon_muted));
    let mut menu = popup(s, "copy-as", t("Copy selection as"), trigger, 192.);
    for id in [
        "copy-png",
        "copy-svg",
        "copy-html",
        "copy-code-css",
        "copy-code-tailwind",
    ] {
        let action = Action::find(id).expect("registered copy action");
        menu = menu.item(action.menu_item(action.title).key(id));
    }
    menu.pour_up(&menu_kit(), layer).shrink_by(0.)
}

fn thumbnail(preview: Option<&ImagePreview>, pixels: Option<&Pixels>) -> El {
    let k = kit();
    let picture = if let (Some(preview), Some(pixels)) = (preview, pixels) {
        let p = &preview.picture;
        let (w, h) = (p.width as f32, p.height as f32);
        let scale = (34. / w).min(52. / h);
        el().size(w * scale, h * scale).pixels(pixels)
    } else {
        icon(&icons::IMAGE, 16.).color(k.c.icon_muted)
    };
    row()
        .key("export-preview")
        .size(34., 52.)
        .center()
        .shrink_by(0.)
        .fill(k.c.bg_base)
        .child(picture)
}

pub(super) fn bytes(n: usize) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{} KB", n.div_ceil(1024))
    } else {
        format!("{:.2} MB", n as f64 / (1024. * 1024.))
    }
}

fn image_detail(
    s: &Ink,
    preview: Option<&ImagePreview>,
    status: Option<&ImageStatus>,
    narrow: bool,
) -> String {
    if status == Some(&ImageStatus::Cancelled) {
        return t("Export stopped").into();
    }
    let state = &s.ext.exports;
    let Some(format) = state.format.image() else {
        return match status {
            Some(ImageStatus::Saved { bytes: size }) => {
                format!("{}   {}", state.format.name(), bytes(*size))
            }
            _ if state.format == Format::Pdf => tn(s.selection.len(), "{0} page", "{0} pages"),
            _ => t("Scalable vector").into(),
        };
    };
    let (w, h) = if let Some(p) = preview {
        p.pixels
    } else {
        let ids = s.selection.iter().map(String::as_str).collect::<Vec<_>>();
        match ink_scene::picture_size(&s.committed().scene, &ids, format, state.scale) {
            Ok(size) => size,
            Err(error) => return error,
        }
    };
    let count = match status {
        Some(ImageStatus::Saved { bytes }) => Some(*bytes),
        _ => preview.and_then(|p| p.bytes),
    };
    match count {
        Some(n) => format!("{w} × {h}{}{}", if narrow { " " } else { "   " }, bytes(n)),
        None => format!("{w} × {h}"),
    }
}

struct Progress {
    detail: String,
    fraction: Option<f32>,
    stopping: bool,
}

fn progress(s: &Ink, status: Option<&ImageStatus>) -> Option<Progress> {
    if let Some((detail, fraction, stopping)) = motion::progress(s) {
        return Some(Progress {
            detail,
            fraction,
            stopping,
        });
    }
    let ImageStatus::Running { step, stopping } = status? else {
        return None;
    };
    let run = s.ext.exports.running.as_ref()?;
    let mut fraction = None;
    let detail = if *stopping || run.key.tab != s.tab_id || run.key.ids != s.selection {
        run.name.clone()
    } else {
        match step {
            None => t("Getting ready").into(),
            Some(ImageStep::Svg) => t("Preparing SVG").into(),
            Some(ImageStep::Picture(PictureStep::Drawing)) => t("Drawing the picture").into(),
            Some(ImageStep::Picture(PictureStep::Encoding)) => {
                tf("Encoding {0}", &[s.ext.exports.format.name()])
            }
            Some(ImageStep::Picture(PictureStep::DrawingGainMap)) => {
                t("Drawing HDR details").into()
            }
            Some(ImageStep::Picture(PictureStep::EncodingGainMap)) => {
                t("Encoding HDR details").into()
            }
            Some(ImageStep::Writing { written, total }) if *total > 0 => {
                fraction = Some(*written as f32 / *total as f32);
                tf(
                    "Writing   {0}%",
                    &[&(written.saturating_mul(100) / total).to_string()],
                )
            }
            Some(ImageStep::Writing { .. }) => t("Writing").into(),
        }
    };
    Some(Progress {
        detail,
        fraction,
        stopping: *stopping,
    })
}

fn stop(s: &Ink, progress: &Progress) -> El {
    let k = kit();
    let reduced = settings::reduced_motion();
    let width = crate::extensions::right_width(s)
        - EDGE * 2.
        - if s.selection.is_empty() {
            0.
        } else {
            REGULAR + 6.
        };
    let label = if progress.stopping {
        "Stopping…"
    } else {
        "Stop"
    };
    let deep = Color::srgb(0x000b4a);
    let blue = Color::srgb(0x0a2bff);
    let sky = Color::srgb(0x4f97ff);
    let mut control = keyboard_button(
        k.interactive_with(
            row()
                .key("export-stop")
                .h(REGULAR)
                .center()
                .fill(deep)
                .role("button")
                .label(t(if progress.stopping {
                    "Stopping export"
                } else {
                    "Stop exporting"
                })),
            Color::srgb(0x0016a0),
            blue,
        ),
    )
    .disabled(progress.stopping);
    if !progress.stopping {
        control = control.on_press(|s: &mut Ink, _: &mut rune::Tx| {
            if motion::running(s) {
                motion::cancel(s)
            } else {
                cancel_image(s)
            }
        });
    }
    if !reduced {
        control = control.child(el().absolute(0., 0.).size(width, REGULAR).radial_gradient(
            [0.5, 0.],
            [width / 2., REGULAR],
            [(0., blue.alpha(0.38)), (1., blue.alpha(0.))],
        ));
        if let Some(fraction) = progress.fraction {
            control = control.child(
                el().key("export-progress")
                    .absolute(0., REGULAR - 2.)
                    .size(width * fraction.clamp(0., 1.), 2.)
                    .linear_gradient(std::f32::consts::FRAC_PI_2, [(0., blue), (1., sky)]),
            );
        }
    }
    control.child(text(t(label)).font(k.ty.small_medium).color(k.c.white))
}

fn action(s: &Ink, status: Option<&ImageStatus>, blocked: bool) -> El {
    let output = s.ext.exports.output;
    let action = output.action();
    let label = match (output, status) {
        (_, Some(ImageStatus::Saved { .. })) => t("Saved").to_owned(),
        (_, Some(ImageStatus::Failed { taken: true, .. })) => t("Choose another name…").to_owned(),
        (Output::Image, _) => s
            .single()
            .and_then(|id| s.committed().node(id))
            .filter(|node| !node.name.trim().is_empty())
            .map(|node| tf("Export {0}…", &[&node.name]))
            .unwrap_or_else(|| t("Export selection…").into()),
        _ => t(action.title).into(),
    };
    super::button(&label, action)
        .control_size(ControlSize::Regular)
        .variant(ButtonVariant::Contrast)
        .disabled(blocked)
        .build(&kit())
        .key("export-selection")
}

fn notice(title: &str, detail: &str) -> El {
    let k = kit();
    row()
        .key("export-warnings")
        .gap(ROW)
        .px(ROW)
        .py(ROW)
        .fill(k.c.layer_02)
        .child(icon(&icons::ALERT, 16.).color(k.c.icon_muted).shrink_by(0.))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .child(
                    text(title)
                        .font(k.ty.small_medium)
                        .color(k.c.text_base)
                        .wrap(),
                )
                .child(super::note(detail)),
        )
}

fn warnings(s: &Ink) -> Option<El> {
    let report = s
        .ext
        .exports
        .report
        .as_ref()
        .filter(|r| r.ids == s.selection && r.tab == s.tab_id)?;
    let warnings = &report.warnings;
    let mut lines = warnings.iter().take(LISTED).cloned().collect::<Vec<_>>();
    if warnings.len() > LISTED {
        lines.push(tn(
            warnings.len() - LISTED,
            "and {0} more change",
            "and {0} more changes",
        ));
    }
    Some(notice(
        t("Changed in the last copy or export"),
        &lines.join("\n"),
    ))
}

pub fn footer(s: &Ink, layer: &mut Vec<El>, room: f32) -> (El, f32) {
    let state = &s.ext.exports;
    if state.batch.open && (state.batch.running() || !running(s)) {
        return super::batch::footer(s, layer, room);
    }
    if ink().wet.is_some() && state.output == Output::Image && !motion::running(s) {
        return super::pour::footer(s, layer, room, warnings(s));
    }
    let output = state.output;
    let narrow = crate::extensions::right_width(s) < 260.;
    let status = image_status(s);
    let active = progress(s, status.as_ref());
    let preview = image_preview(s);
    let picture = preview.as_ref().and_then(|result| result.as_deref().ok());
    let k = kit();
    let mut warning = None;
    let mut blocked = None;
    let detail = if let Some(progress) = &active {
        progress.detail.clone()
    } else {
        if let Some(ImageStatus::Failed { title, detail, .. }) = &status {
            warning = Some(notice(title, detail));
        }
        match output {
            Output::Image => {
                if let Some(Err(error)) = &preview {
                    warning.get_or_insert_with(|| notice(t("The preview couldn’t load"), error));
                }
                image_detail(s, picture, status.as_ref(), narrow)
            }
            Output::Motion => match motion::plan(s) {
                Ok(plan) => {
                    if state.motion.format == FilmFormat::Lottie {
                        warning = Some(super::note(t(motion::LOTTIE)));
                    }
                    format!(
                        "{} × {}  {}",
                        plan.width,
                        plan.height,
                        tn(plan.frames as usize, "{0} frame", "{0} frames")
                    )
                }
                Err(reason) => {
                    blocked = Some(reason);
                    t("Motion").into()
                }
            },
            Output::Clickable => {
                if let Err(reason) = (output.action().ready)(s) {
                    blocked = Some(t(reason).to_owned());
                }
                let name =
                    crate::prototype::selected_name(s).unwrap_or_else(|| t("Choose a screen"));
                tf("Start screen   {0}", &[name])
            }
            Output::Code(_) | Output::Effect => {
                if let Err(reason) = (output.action().ready)(s) {
                    blocked = Some(t(reason).to_owned());
                }
                tn(s.selection.len(), "{0} layer", "{0} layers")
            }
        }
    };
    let mut accessories = Vec::new();
    let mut extra = 0_f32;
    if let Some(reason) = &blocked {
        warning = Some(super::note(reason));
    }
    if active.is_none() {
        if let Some(message) = warning.or_else(|| warnings(s)) {
            accessories.push(message);
            extra += 70.;
        }
        if output == Output::Motion {
            extra += REGULAR + ROW;
            accessories.push(
                row()
                    .gap(HAIR)
                    .child(scale_menu(s, layer, narrow))
                    .child(motion_parameter(s, layer, true))
                    .child(background_menu(s, layer)),
            );
        }
    }

    let mut controls = row().w_full().h(REGULAR).gap(HAIR);
    if output == Output::Image {
        controls = controls.child(scale_menu(s, layer, narrow));
    }
    controls = controls.child(format_menu(s, layer));
    if output == Output::Image {
        controls = controls.child(background_menu(s, layer));
    } else if output == Output::Motion {
        controls = controls.child(motion_parameter(s, layer, false));
    }
    let words = text(&detail)
        .key("export-detail")
        .font(k.ty.mono)
        .color(if active.is_some() {
            k.c.text_base
        } else {
            k.c.text_muted
        })
        .live_region(rune::LiveRegion::Polite)
        .help(&detail)
        .min_w(0.)
        .truncate();
    let primary = if let Some(progress) = &active {
        stop(s, progress)
    } else {
        action(s, status.as_ref(), blocked.is_some())
    };
    let options = row()
        .gap(if narrow { ROW } else { EDGE })
        .h(52.)
        .child(thumbnail(picture, state.preview_pixels.as_ref()))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .gap(ROW)
                .child(controls)
                .child(words),
        );
    let buttons = row()
        .h(REGULAR)
        .gap(6.)
        .child(primary.min_w(0.).grow(1.))
        .children((!s.selection.is_empty()).then(|| copies(s, layer)));
    let footer = panel(options, buttons);
    let mut height = 112.;
    let mut out = col()
        .key("section/inspector/export")
        .role("group")
        .label(t("Export"))
        .shrink_by(0.);
    if !accessories.is_empty() {
        let extra = extra.min((room - height - REGULAR).max(REGULAR));
        out = out.child(
            k.scroll_bar(
                col()
                    .key("export-options")
                    .h(extra)
                    .px(EDGE)
                    .gap(ROW)
                    .pb(ROW)
                    .scroll(ScrollSpec::default())
                    .children(accessories.into_iter().map(|item| item.shrink_by(0.))),
            ),
        );
        height += extra;
    }
    (out.child(footer).h(height), height)
}
