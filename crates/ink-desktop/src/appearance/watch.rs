//! Notices when linked image files differ from the copies in the design on screen.
//!
//! Only files inside the design's own folder are looked at. Web addresses, links that leave the
//! folder and symbolic links wait for the user, as in `images`. Nothing here changes the document.

use std::{
    collections::BTreeMap,
    fs::{self, Metadata},
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant, SystemTime},
};

use ink_model::{Document, Link};
use rune::{El, col, row, text};

use super::images;
use crate::{
    icons,
    settings::tn,
    state::Ink,
    theme::{ink, kit},
    widgets::{dot, mini, surface},
};

const LOOK_AGAIN: Duration = Duration::from_secs(3);

type Stamp = (SystemTime, u64);

#[derive(Default)]
pub struct Watch {
    tab: u64,
    due: Option<Instant>,
    /// A look in progress on another thread.
    looking: Option<Receiver<Look>>,
    last: Look,
    /// Changes the user dismissed, until the file is saved again.
    dismissed: BTreeMap<String, Stamp>,
}

#[derive(Clone, Default)]
struct Look {
    /// The document `files` was collected from.
    document: Weak<Document>,
    /// File links by the asset that holds their copy.
    files: Arc<[(String, String)]>,
    seen: BTreeMap<String, Seen>,
}

#[derive(Clone)]
struct Seen {
    path: PathBuf,
    stamp: Stamp,
    /// The copy the file was compared with.
    copy: Arc<[u8]>,
    /// False while the file may still be being written, before it is read.
    settled: bool,
    changed: bool,
}

/// Collects the last look and starts the next one. True when other images are out of date.
pub fn poll(s: &mut Ink) -> bool {
    if s.at_home {
        return false;
    }
    if s.ext.appearance.watch.tab != s.tab_id {
        s.ext.appearance.watch = Watch {
            tab: s.tab_id,
            ..Watch::default()
        };
    }
    let watch = &mut s.ext.appearance.watch;
    let mut news = false;
    match watch.looking.as_ref().map(Receiver::try_recv) {
        Some(Err(TryRecvError::Empty)) => return false,
        Some(Ok(look)) => {
            let changed = |look: &Look| -> Vec<String> {
                let seen = look.seen.iter().filter(|(_, seen)| seen.changed);
                seen.map(|(id, _)| id.clone()).collect()
            };
            news = changed(&watch.last) != changed(&look);
            // A dismissed change comes back once its file is saved again.
            watch.dismissed.retain(|id, stamp| {
                let kept = look.seen.get(id).is_some_and(|seen| seen.stamp == *stamp);
                news |= !kept;
                kept
            });
            watch.last = look;
            watch.looking = None;
        }
        Some(Err(TryRecvError::Disconnected)) => watch.looking = None,
        None => {}
    }

    let now = Instant::now();
    if watch.due.is_some_and(|due| now < due) {
        return news;
    }
    watch.due = Some(now + LOOK_AGAIN);
    let folder = images::folder(s).filter(|folder| is_local(folder));
    let document = s.full().clone();
    let watch = &mut s.ext.appearance.watch;
    let Some(folder) = folder else {
        news |= !watch.last.seen.is_empty();
        watch.last = Look::default();
        return news;
    };
    let same = std::ptr::eq(watch.last.document.as_ptr(), Arc::as_ptr(&document));
    if same && watch.last.files.is_empty() {
        return news;
    }
    let last = watch.last.clone();
    let (send, looking) = mpsc::channel();
    watch.looking = Some(looking);
    std::thread::spawn(move || {
        // Nobody listens any more once the tab is left.
        send.send(look(&folder, &document, same, last)).ok();
    });
    news
}

/// Whether a design's folder can be read without reaching over the network. The owner's path is
/// canonical, so a mapped Windows drive shows up as the share it stands for. macOS mounts shares
/// and external disks alike in `/Volumes`, so neither counts there.
fn is_local(folder: &Path) -> bool {
    ink_owner::links::local_root(folder).is_some()
        && !(cfg!(target_os = "macos") && folder.starts_with("/Volumes"))
}

fn look(folder: &Path, document: &Arc<Document>, same: bool, last: Look) -> Look {
    let files = if same {
        last.files
    } else {
        let links = images::links(document).into_iter();
        links
            .filter_map(|(id, link)| match link {
                Link::File { path } => Some((id, path)),
                Link::Web { .. } => None,
            })
            .collect()
    };
    let seen = files
        .iter()
        .filter_map(|(id, link)| {
            let copy = &document.assets.get(id)?.data;
            Some((id.clone(), compare(folder, link, copy, last.seen.get(id))?))
        })
        .collect();
    Look {
        document: Arc::downgrade(document),
        files,
        seen,
    }
}

/// `None` when the file is missing, can't be read or is not one to look at unasked.
fn compare(folder: &Path, link: &str, copy: &Arc<[u8]>, before: Option<&Seen>) -> Option<Seen> {
    let path = inside(folder, link)?;
    let about = fs::symlink_metadata(&path).ok()?;
    if !about.is_file() || about.len() > images::MOST_BYTES || is_online_only(&about) {
        return None;
    }
    let mut now = Seen {
        path,
        stamp: (about.modified().ok()?, about.len()),
        copy: copy.clone(),
        settled: true,
        changed: false,
    };
    if let Some(before) = before.filter(|before| before.path == now.path) {
        let compared = Arc::ptr_eq(&before.copy, copy);
        if before.stamp != now.stamp {
            now.settled = false;
            now.changed = before.changed && compared;
            return Some(now);
        }
        if before.settled && compared {
            return Some(before.clone());
        }
    }
    now.changed = images::read(&now.path).ok()?.data != *copy;
    Some(now)
}

/// The file a link names, if the way there stays in `folder`. Stops at the first step that would
/// leave, so nothing outside is touched, not even to see whether it exists.
fn inside(folder: &Path, link: &str) -> Option<PathBuf> {
    Link::File { path: link.into() }.validate().ok()?;
    let mut path = folder.to_owned();
    let mut depth = 0usize;
    for part in link
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
    {
        if part == ".." {
            depth = depth.checked_sub(1)?;
            path.pop();
            continue;
        }
        depth += 1;
        path.push(part);
        let metadata = fs::symlink_metadata(&path).ok()?;
        if metadata.is_symlink() || is_online_only(&metadata) {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const REPARSE_POINT: u32 = 0x400;
            if metadata.file_attributes() & REPARSE_POINT != 0 {
                return None;
            }
        }
    }
    Some(path)
}

/// Whether reading the file would make a sync client such as OneDrive download it.
#[cfg(windows)]
fn is_online_only(about: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    about.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

/// Whether reading the file would make iCloud or another file provider download it.
#[cfg(target_os = "macos")]
fn is_online_only(about: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    about.st_flags() & SF_DATALESS != 0
}

/// The out-of-date images of the design on screen, by asset. A copy that was refreshed or replaced
/// since the last look no longer counts.
fn changed(s: &Ink) -> impl Iterator<Item = (&String, &Seen)> {
    let watch = &s.ext.appearance.watch;
    let here = watch.tab == s.tab_id;
    watch.last.seen.iter().filter(move |(id, seen)| {
        here && seen.changed
            && s.full()
                .assets
                .get(*id)
                .is_some_and(|asset| Arc::ptr_eq(&asset.data, &seen.copy))
    })
}

pub fn is_changed(s: &Ink, asset: &str) -> bool {
    changed(s).any(|(id, _)| id == asset)
}

fn refresh(s: &mut Ink) {
    let ids: Vec<String> = changed(s).map(|(id, _)| id.clone()).collect();
    let mut links = images::links(s.full());
    links.retain(|(id, _)| ids.contains(id));
    if !links.is_empty() {
        images::reload(s, links, None, false, false);
    }
}

fn dismiss(s: &mut Ink) {
    let stamps = changed(s)
        .map(|(id, seen)| (id.clone(), seen.stamp))
        .collect();
    s.ext.appearance.watch.dismissed = stamps;
}

/// Offers to refresh the images whose files changed, until that is done or dismissed.
pub fn bar(s: &Ink) -> Option<El> {
    let k = &*kit();
    let dismissed = &s.ext.appearance.watch.dismissed;
    let changed: Vec<_> = changed(s).collect();
    if changed
        .iter()
        .all(|(id, seen)| dismissed.get(*id) == Some(&seen.stamp))
    {
        return None;
    }
    let names: Vec<_> = changed
        .iter()
        .filter_map(|(_, seen)| Some(seen.path.file_name()?.to_string_lossy()))
        .collect();
    let names = names.join(", ");
    let title = tn(
        changed.len(),
        "{0} linked image changed",
        "{0} linked images changed",
    );
    Some(
        surface(row().key("images-changed"))
            .pl(14.)
            .pr(7.)
            .py(8.)
            .gap(12.)
            .items_center()
            .role("status")
            .child(dot(ink().live, 7.))
            .child(
                col()
                    .max_w(420.)
                    .min_w(0.)
                    .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).wrap())
                    .child(
                        text(names.clone())
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .truncate()
                            .help_when_truncated(names),
                    ),
            )
            .child(
                images::loader(
                    "images-refresh",
                    "Refresh",
                    images::is_updating(s),
                    |s, _| refresh(s),
                )
                .h(24.),
            )
            .child(mini(
                "images-dismiss".into(),
                &icons::CLOSE,
                "Dismiss",
                |s, _| dismiss(s),
            )),
    )
}
