//! The Updates, What’s new and About sections.

use crate::widgets::Button;
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Markdown, MarkdownStyle, MissingImage};

use super::{
    Panel, Section, change, news, open,
    preferences::{action, setting, setting_with_detail, switch},
    prefs, t, tf,
};
use crate::{
    brand, icons,
    state::Ink,
    theme::{ink, kit},
    updates,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SITE: &str = "https://ink.stormix.dev";
const SOURCE: &str = env!("CARGO_PKG_REPOSITORY");
const NOTICES: &str = "THIRD-PARTY-NOTICES.md";
const ACTION_WIDTH: f32 = 142.;

fn visit(s: &mut Ink, tx: &mut Tx, address: &str) {
    if let Err(error) = tx.open_url(address) {
        s.fail(t("The page couldn’t be opened"), error.to_string());
    }
}

fn show_news(key: &str) -> El {
    setting(
        "What’s new",
        "Release notes for every version in this build.",
        action(key, "Show", None, |s, tx| {
            open(s, Panel::Settings(Section::News), tx)
        })
        .w(ACTION_WIDTH)
        .label(t("Show release notes")),
    )
}

pub(super) fn updates(s: &Ink) -> Vec<El> {
    let title = tf("Ink {0}", &[&brand::version()]);
    let mut rows = col().w_full().pt(26.).gap(20.);
    match updates::ready() {
        Ok(()) => {
            rows = rows.child(setting_with_detail(
                &title,
                &updates::status(s),
                Button::new(t("Check now"))
                    .variant(ButtonVariant::Neutral)
                    .disabled(updates::checking(s))
                    .on_press(updates::show)
                    .build(&kit())
                    .key("updates/check")
                    .w(ACTION_WIDTH),
            ));
            rows = rows.child(switch(
                "Look for new versions",
                "Check GitHub once a day. Ink asks before installing an update.",
                |p| p.check_updates,
                |p, on| p.check_updates = on,
            ));
        }
        Err(reason) => rows = rows.child(setting_with_detail(&title, t(reason), el())),
    }
    vec![rows.child(show_news("updates/news"))]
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
        let current = (release.version == VERSION)
            .then(|| text(t("This version")).font(k.ty.ui).color(k.c.text_muted));
        rows.push(
            row()
                .key(format!("news/{}", release.version))
                .w_full()
                .mt(if at == 0 { 30. } else { 40. })
                .pb(18.)
                .mb(20.)
                .border_sides([0., 0., 1., 0.], k.c.border_base)
                .gap(16.)
                .items_center()
                .child(
                    text(tf("Ink {0}", &[release.version]))
                        .min_w(112.)
                        .font(ink().panel_title)
                        .color(k.c.text_base),
                )
                .children(current)
                .child(el().grow(1.))
                .child(text(day(release.day)).font(k.ty.mono).color(k.c.text_muted)),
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
                .mt(30.)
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
    [
        folder.join(NOTICES),
        folder.join("../Resources").join(NOTICES),
    ]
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
    let platform = if cfg!(windows) { "Windows" } else { "macOS" };
    let links = [
        setting_with_detail(
            "Version",
            &tf("Ink {0} for {1}", &[&brand::version(), platform]),
            action("about/copy", "Copy details", None, |_, tx| {
                tx.copy_then(details(), |s: &mut Ink, result, _| match result {
                    Ok(()) => s.say(t("Version details copied"), ""),
                    Err(rune::CopyError::Superseded) => {}
                    Err(error) => s.fail(t("The version couldn’t be copied"), error.to_string()),
                });
            })
            .w(ACTION_WIDTH),
        ),
        show_news("about/news"),
        setting(
            "Website",
            "ink.stormix.dev",
            action("about/site", "Open", None, |s, tx| visit(s, tx, SITE))
                .w(ACTION_WIDTH)
                .label(t("Open Ink’s website")),
        ),
        setting(
            "Source code",
            "Ink is free software under the GNU AGPL, version 3.",
            action("about/source", "Open", None, |s, tx| visit(s, tx, SOURCE))
                .w(ACTION_WIDTH)
                .label(t("Open source code")),
        ),
        setting(
            "Third-party notices",
            "Licenses for the libraries, fonts and icons in Ink.",
            action("about/notices", "Open", None, show_notices)
                .w(ACTION_WIDTH)
                .label(t("Open third-party notices")),
        ),
        setting(
            "Report a problem",
            "Open a new issue with your version filled in.",
            action("about/report", "Open", None, |s, tx| {
                let version = brand::version().replace(' ', "+");
                let page = format!("{SOURCE}/issues/new?template=bug-report.yml&version={version}");
                visit(s, tx, &page);
            })
            .w(ACTION_WIDTH)
            .label(t("Open a new issue")),
        ),
    ];
    vec![
        brand::banner(),
        col().w_full().mt(32.).gap(16.).children(links),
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
