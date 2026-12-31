//! Exact structural matches with editable text differences. Only compare siblings.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use ink_model::{Command, Document, Kind, Node, Theme};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Finding, Report};

const RULE: &str = "component.repeated";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub occurrences: Vec<String>,
    /// Master layer IDs, in reading order.
    pub varying_text: Vec<String>,
}

impl Suggestion {
    pub fn detail(&self, doc: &Document) -> String {
        let names = |ids: &[String], limit: usize| {
            ids.iter()
                .take(limit)
                .map(|id| {
                    doc.nodes.get(id).map_or(id.as_str(), |n| {
                        if n.name.trim().is_empty() {
                            id.as_str()
                        } else {
                            n.name.as_str()
                        }
                    })
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let groups = names(&self.occurrences, 3);
        if self.varying_text.is_empty() {
            format!("{groups}\nIdentical content")
        } else {
            format!(
                "{groups}\nDifferent text in {}",
                names(&self.varying_text, 4)
            )
        }
    }
}

// Intern the shape of each branch once. Positions matter inside the branch,
// but a row of cards can start anywhere.
fn shape(n: &Node, children: &[usize], root: bool) -> Vec<u8> {
    let mut layer = n.clone();
    layer.id.clear();
    layer.name.clear();
    layer.children.clear();
    if root {
        layer.x = 0.;
        layer.y = 0.;
    }
    if n.kind == Kind::Text {
        layer.text.clear();
    }
    serde_json::to_vec(&(layer, children)).expect("serializable layer")
}

fn eligible(n: &Node) -> bool {
    n.visible
        && !n.locked
        && !n.component
        && n.kind != Kind::Instance
        && n.script.is_none()
        && n.design.interactions.is_empty()
        && n.design.prototype.is_empty()
        && n.design.motion.is_empty()
        && !n.design.bindings.contains_key("visible")
        && !n.design.bindings.contains_key("rotation")
}

fn walk<'a>(doc: &'a Document, id: &'a str) -> Vec<&'a Node> {
    let mut pending = vec![id];
    let mut nodes = vec![];
    while let Some(node) = pending.pop().and_then(|id| doc.nodes.get(id)) {
        pending.extend(node.children.iter().rev().map(String::as_str));
        nodes.push(node);
    }
    nodes
}

pub(super) fn check(doc: &Document, scope: &BTreeMap<String, Theme>, report: &mut Report) {
    report.record(RULE, None);
    let mut pending: Vec<_> = doc.roots.iter().rev().map(|id| (None, id)).collect();
    let mut order = vec![];
    while let Some((parent, id)) = pending.pop() {
        let Some(n) = doc.nodes.get(id).filter(|n| eligible(n)) else {
            continue;
        };
        order.push((parent, n));
        pending.extend(n.children.iter().rev().map(|child| (Some(id), child)));
    }
    let mut intern = HashMap::new();
    let mut shapes = HashMap::new();
    let mut groups = HashMap::<_, Vec<_>>::new();
    for &(parent, n) in order.iter().rev() {
        if !scope.contains_key(&n.id) {
            continue;
        }
        let Some(kids) = n
            .children
            .iter()
            .map(|id| shapes.get(id).copied())
            .collect::<Option<Vec<usize>>>()
        else {
            continue;
        };
        let next = intern.len();
        shapes.insert(&n.id, *intern.entry(shape(n, &kids, false)).or_insert(next));
        if matches!(n.kind, Kind::Frame | Kind::Group)
            && kids.len() >= 2
            && !doc.slides.contains(&n.id)
        {
            groups
                .entry((parent, shape(n, &kids, true)))
                .or_default()
                .push(n);
        }
    }
    let mut candidates = HashMap::new();
    for mut matches in groups.into_values().filter(|g| g.len() >= 3) {
        matches.reverse();
        candidates.insert(&matches[0].id, matches);
    }
    let mut covered = BTreeSet::new();
    for (_, n) in order {
        if covered.contains(&n.id) {
            continue;
        }
        let Some(matches) = candidates.remove(&n.id) else {
            continue;
        };
        let first = walk(doc, &n.id);
        let mut varied = BTreeSet::new();
        for other in &matches {
            for (a, b) in first.iter().zip(walk(doc, &other.id)) {
                covered.insert(&b.id);
                if a.text != b.text {
                    varied.insert(&a.id);
                }
            }
        }
        let varying: Vec<_> = first
            .iter()
            .filter(|node| varied.contains(&node.id))
            .collect();
        let suggestion = Suggestion {
            occurrences: matches.iter().map(|n| n.id.clone()).collect(),
            varying_text: varying.iter().map(|n| n.id.clone()).collect(),
        };
        report.findings.push(Finding {
            rule: RULE.into(),
            id: n.id.clone(),
            property: "component".into(),
            magnitude: matches.len() as f32,
            message: format!(
                "{} matching groups · {}",
                matches.len(),
                suggestion.detail(doc)
            ),
            component: Some(suggestion),
            ..Default::default()
        });
    }
}

/// Consume a suggestion only against the snapshot that produced it.
pub fn convert(doc: &Document, suggestion: &Suggestion) -> Result<Vec<Command>, String> {
    let ids = &suggestion.occurrences;
    let stale = "Run Design checks again before creating a component.";
    let master = ids.first().filter(|_| ids.len() >= 3).ok_or(stale)?;
    let parent = doc.nodes.values().find(|n| n.children.contains(master));
    let siblings = parent.map_or(&doc.roots, |n| &n.children);
    let source = walk(doc, master);
    let mut paths = HashMap::<&String, String>::new();
    for layer in &source {
        for child in &layer.children {
            let path = if &layer.id == master {
                child.clone()
            } else {
                format!("{}/{child}", paths[&layer.id])
            };
            paths.insert(child, path);
        }
    }
    let protected: BTreeSet<_> = doc
        .nodes
        .values()
        .flat_map(Node::targets)
        .map(|t| t.to)
        .chain(doc.comments.iter().filter_map(|c| c.node_id.clone()))
        .collect();
    let mut commands = vec![Command::MakeComponent { id: master.clone() }];
    for id in &ids[1..] {
        let index = siblings.iter().position(|v| v == id).ok_or(stale)?;
        let branch = walk(doc, id);
        let n = *branch.first().ok_or(stale)?;
        if branch.len() != source.len() {
            return Err(stale.into());
        }
        let mut node = Node {
            id: id.clone(),
            kind: Kind::Instance,
            name: n.name.clone(),
            page_id: n.page_id.clone(),
            master: Some(master.clone()),
            x: n.x,
            y: n.y,
            width: n.width,
            height: n.height,
            width_mode: n.width_mode,
            height_mode: n.height_mode,
            flow: n.flow,
            rotation: n.rotation,
            flip_x: n.flip_x,
            flip_y: n.flip_y,
            export_settings: n.export_settings.clone(),
            ..Default::default()
        };
        for (i, (a, b)) in source.iter().zip(branch).enumerate() {
            if !eligible(b)
                || a.children.len() != b.children.len()
                || shape(a, &[], i == 0) != shape(b, &[], i == 0)
            {
                return Err(stale.into());
            }
            if i == 0 {
                continue;
            }
            if protected.contains(&b.id) {
                return Err(
                    "Move comments or prototype links off inner layers before converting.".into(),
                );
            }
            let mut patch = ink_model::Patch::new();
            if a.text != b.text {
                patch.insert("text".into(), json!(b.text));
            }
            if a.name != b.name {
                patch.insert("name".into(), json!(b.name));
            }
            if !patch.is_empty() {
                node.overrides.insert(paths[&a.id].clone(), patch);
            }
        }
        commands.push(Command::Delete { id: id.clone() });
        commands.push(Command::Create {
            node,
            parent: parent.map(|n| n.id.clone()),
            index: Some(index),
        });
    }
    Ok(commands)
}
