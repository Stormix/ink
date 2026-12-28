//! The Updates, What’s new and About sections.

use rune::{El, Tx, el, row, text};
use rune_kit::{Markdown, MarkdownStyle, MissingImage};

use super::{
    Section, change, news,
    preferences::{action, jump, setting, setting_with_detail, switch},
    prefs, t, tf,
};
use crate::{
    brand, icons,
    state::Ink,
    theme::{ink, kit, space},
    updates,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SITE: &str = "https://ink.stormix.dev";
const SOURCE: &str = env!("CARGO_PKG_REPOSITORY");
const NOTICES: &str = "THIRD-PARTY-NOTICES.md";

fn visit(s: &mut Ink, tx: &mut Tx, address: &str) {
    if let Err(error) = tx.open_url(address) {
        s.fail(t("The page couldn’t be opened"), error.to_string());
    }
}

// Updates

pub(super) fn updates(s: &Ink) -> Vec<El> {
    let title = tf("Ink {0}", &[&brand::version()]);
    let mut rows = Vec::new();
    match updates::ready() {
        Ok(()) => {
            rows.push(setting_with_detail(
                &title,
                &updates::status(s),
                action("updates/check", "Check now", None, updates::show),
            ));
            rows.push(switch(
                "Look for new versions",
                "Asks GitHub once a day. Nothing is installed until you say so.",
                |p| p.check_updates,
                |p, on| p.check_updates = on,
            ));
        }
        Err(reason) => rows.push(setting_with_detail(&title, t(reason), el())),
    }
    rows.push(jump(
        "What’s new",
        "Release notes for every version in this build.",
        "updates/news",
        Section::News,
    ));
    rows
}

// What’s new

/// `2026-12-28` as `28 December 2026`.
fn day(text: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mut parts = text.split('-');
    let (Some(year), Some(month), Some(date)) = (parts.next(), parts.next(), parts.next()) else {
        return text.into();
    };
    let name = month
        .parse::<usize>()
        .ok()
        .and_then(|month| MONTHS.get(month.wrapping_sub(1)));
    match (name, date.parse::<u32>()) {
        (Some(name), Ok(date)) => format!("{date} {} {year}", t(name)),
        _ => text.into(),
    }
}

/// The release page for every version, when this build has one.
pub(super) fn all_releases() -> Option<El> {
    let page = updates::page()?;
    Some(action(
        "news/all",
        "All releases",
        Some(&icons::EXTERNAL),
        move |s, tx| visit(s, tx, &page),
    ))
}

pub(super) fn news() -> Vec<El> {
    let k = &*kit();
    let style = MarkdownStyle::from_kit(k)
        .body_font(ink().reading)
        .paragraph_margin(0., 8.)
        .heading_margin(3, 10., 4.);
    let mut rows = Vec::new();
    for (at, release) in news::releases().enumerate() {
        if at > 0 {
            rows.push(
                el().w_full()
                    .h(1.)
                    .mt(space::ROW)
                    .mb(space::EDGE)
                    .fill(k.c.border_base),
            );
        }
        let badge = (release.version == VERSION).then(|| {
            row()
                .h(20.)
                .px(space::LABEL)
                .items_center()
                .radius(k.radius.xs)
                .fill(ink().row)
                .child(text(t("This version")).font(k.ty.small).color(ink().on_row))
        });
        rows.push(
            row()
                .key(format!("news/{}", release.version))
                .w_full()
                .pt(space::TIGHT)
                .pb(space::TIGHT)
                .gap(space::ROW)
                .items_center()
                .child(
                    text(tf("Ink {0}", &[release.version]))
                        .font(ink().panel_title)
                        .color(k.c.text_base),
                )
                .children(badge)
                .child(el().grow(1.))
                .child(text(day(release.day)).font(k.ty.ui).color(k.c.text_muted)),
        );
        rows.push(
            Markdown::new(release.notes)
                .key(format!("news/{}/notes", release.version))
                .selectable(true)
                .html_as_text(true)
                .link_menu(false)
                .missing_image(MissingImage::AltText)
                .render(&style),
        );
    }
    if rows.is_empty() {
        rows.push(
            text(t("This build has no release notes."))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    rows
}

// About

/// What to paste into a report: the version, where it was built from and what it runs on.
fn details() -> String {
    format!(
        "Ink {}\n{} {}",
        brand::version(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// The notices that came with Ink. A build run from its checkout has none beside it.
fn shipped_notices() -> Option<std::path::PathBuf> {
    let program = std::env::current_exe().ok()?;
    let folder = program.parent()?;
    [folder.join(NOTICES), folder.join("../Resources").join(NOTICES)]
        .into_iter()
        .find(|file| file.is_file())
}

fn show_notices(s: &mut Ink, tx: &mut Tx) {
    let Some(file) = shipped_notices() else {
        return visit(s, tx, &format!("{SOURCE}/blob/main/{NOTICES}"));
    };
    if let Err(error) = tx.open_path(&file) {
        s.fail(t("The notices couldn’t be opened"), error.to_string());
    }
}

pub(super) fn rows() -> Vec<El> {
    let external = Some(&icons::EXTERNAL);
    vec![
        brand::banner(),
        el().h(space::ROW),
        setting_with_detail(
            "Version",
            &brand::version(),
            action(
                "about/copy",
                "Copy details",
                Some(&icons::COPY),
                |_, tx| {
                    tx.copy_then(details(), |s: &mut Ink, result, _| match result {
                        Ok(()) => s.say(t("Version details copied"), ""),
                        Err(rune::CopyError::Superseded) => {}
                        Err(error) => {
                            s.fail(t("The version couldn’t be copied"), error.to_string())
                        }
                    });
                },
            ),
        ),
        jump(
            "What’s new",
            "Release notes for every version in this build.",
            "about/news",
            Section::News,
        ),
        setting(
            "Website",
            "ink.stormix.dev",
            action("about/site", "Open", external, |s, tx| visit(s, tx, SITE)),
        ),
        setting(
            "Source code",
            "Ink is free software under the GNU AGPL, version 3.",
            action("about/source", "Open", external, |s, tx| {
                visit(s, tx, SOURCE)
            }),
        ),
        setting(
            "Third-party notices",
            "Licences of the libraries, fonts and icons in Ink.",
            action("about/notices", "Open", external, show_notices),
        ),
        setting(
            "Report a problem",
            "Opens a new issue with your version filled in.",
            action("about/report", "Open", external, |s, tx| {
                let version = brand::version().replace(' ', "+");
                let page = format!("{SOURCE}/issues/new?template=bug-report.yml&version={version}");
                visit(s, tx, &page);
            }),
        ),
    ]
}

/// Says once that Ink was updated, with the way to its notes. A first run says nothing.
pub fn greet(s: &mut Ink) {
    let seen = prefs().seen_version.clone();
    // Stands in for an older version, to see the message without installing one.
    #[cfg(debug_assertions)]
    let seen = std::env::var("INK_SEEN_VERSION").unwrap_or(seen);
    if seen == VERSION {
        return;
    }
    let had_settings = super::exist();
    change(|p| p.seen_version = VERSION.into());
    if (seen.is_empty() && !had_settings) || !news::has(VERSION) {
        return;
    }
    s.say(tf("Ink {0} is installed", &[VERSION]), "");
    s.offer(crate::state::Offer::News);
}
