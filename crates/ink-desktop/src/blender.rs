//! Models sent from Blender: letting a Blender window add them to one design, placing them and
//! updating every view of one that is there already.

use std::collections::HashMap;

use ink_agent::blender::{self, Ask, Endpoint, Reply};
use ink_model::{Asset, Command};
use serde_json::json;

use crate::{
    edit,
    files::{self, OpenedModel},
    settings::{t, tf},
    state::{Confirm, Ink},
    tabs,
};

/// Starts the ID of an asset that Blender keeps up to date. A copy under another ID stands alone.
const LINKED: &str = "blender-";

#[derive(Default)]
pub struct State {
    _endpoint: Option<Endpoint>,
    /// The tab each paired Blender window can add models to, by token.
    links: HashMap<String, u64>,
}

/// A Blender window waiting for an answer.
pub struct Pairing {
    pub file: String,
    pub tab: u64,
    reply: Reply,
}

/// Lets the add-on find this window.
pub fn start(s: &mut Ink) {
    let link = s.link.clone();
    let endpoint = ink_owner::Library::default_root().and_then(|root| {
        blender::listen(&s.pipe, &root.join("blender"), move |ask, reply| {
            link.post(Box::new(move |s, _| receive(s, ask, reply)));
        })
    });
    match endpoint {
        Ok(endpoint) => s.ext.blender._endpoint = Some(endpoint),
        Err(error) => eprintln!("ink: Blender can’t connect: {error:#}"),
    }
}

fn receive(s: &mut Ink, ask: Ask, reply: Reply) {
    match ask {
        Ask::Pair { file } => {
            if s.at_home || tabs::is_opening(s) {
                return reply.send(Err(t("Open a design in Ink first").into()));
            }
            if crate::chrome::has_dialog(s) {
                return reply.send(Err(t("Close the dialog in Ink first").into()));
            }
            let tab = s.tab_id;
            s.confirm = Some(Confirm::Blender(Pairing { file, tab, reply }));
        }
        Ask::Send(model) => send(s, model, reply),
    }
}

/// Takes back a question that Blender no longer waits on.
pub fn poll(s: &mut Ink) -> bool {
    let is_over = |confirm: &mut Confirm| match confirm {
        Confirm::Blender(pairing) => pairing.reply.is_closed(),
        _ => false,
    };
    s.confirm.take_if(is_over).is_some()
}

pub fn accept(s: &mut Ink, Pairing { tab, reply, .. }: Pairing) {
    if !tabs::is_open(s, tab) {
        return reply.send(Err(t("The design was closed").into()));
    }
    let token = uuid::Uuid::new_v4().simple().to_string();
    let answer = json!({ "token": token, "document": tabs::title(s, tab) });
    s.ext.blender.links.insert(token, tab);
    reply.send(Ok(answer));
}

pub fn decline(pairing: Pairing) {
    pairing.reply.send(Err(t("Declined in Ink").into()));
}

fn send(s: &mut Ink, model: blender::Model, reply: Reply) {
    let Some(&tab) = s.ext.blender.links.get(&model.token) else {
        return reply.send(Err(t("Connect to Ink again").into()));
    };
    let Some(base) = tabs::with(s, tab, |s| s.owner.revision()) else {
        s.ext.blender.links.remove(&model.token);
        return reply.send(Err(t("The design was closed. Connect again.").into()));
    };
    let blender::Model {
        source, name, data, ..
    } = model;
    s.link.run(
        move || files::open_model(data),
        move |s, read, _| {
            if reply.is_closed() {
                return;
            }
            let placed = read.and_then(|read| {
                tabs::with(s, tab, |s| put(s, base, &source, &name, read))
                    .unwrap_or_else(|| Err(t("The design was closed. Connect again.").into()))
            });
            reply.send(placed.map(|placed| json!({ "placed": placed })));
        },
    );
}

/// Updates every view of a model in one undo step, or places it. True when it was placed.
fn put(
    s: &mut Ink,
    base: u64,
    source: &str,
    name: &str,
    (asset, _opened): (Asset, OpenedModel),
) -> Result<bool, String> {
    let id = format!("{LINKED}{source}");
    if !s.finish_drafts() {
        return Err(t("Finish the edit in Ink first").into());
    }
    let is_shown = |node| edit::uses_asset(node, &id);
    let is_shown = s.full().nodes.values().any(is_shown);
    if !is_shown {
        let at = s.view.to_world(s.view.size.map(|side| side / 2.));
        return match files::place_model(s, name.to_owned(), id, asset, at) {
            true => Ok(true),
            false => Err(t("The model couldn’t be placed").into()),
        };
    }
    if s.full().assets.get(&id) == Some(&asset) {
        return Ok(false);
    }
    let commands = vec![Command::PutAsset { id, asset }];
    if !s.apply_from(base, "Update from Blender", commands) {
        return Err(t("The design changed meanwhile. Send the model again.").into());
    }
    s.say(tf("Updated {0} from Blender", &[name]), "");
    Ok(false)
}

pub fn is_linked(asset: &str) -> bool {
    asset.starts_with(LINKED)
}
