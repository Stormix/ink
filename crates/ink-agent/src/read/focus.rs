use super::*;
use crate::direction;

pub fn focus(
    snapshot: &Snapshot,
    id: &str,
    page: Option<&str>,
    session: &str,
) -> Result<Value, Fault> {
    let doc = &snapshot.document;
    let page = node_page(snapshot, id, page)?;
    let mut at = Some(id);
    let mut relevant = HashSet::new();
    let mut chain = Vec::new();
    while let Some(key) = at {
        let item = snapshot.scene.get(key);
        let node = doc
            .nodes
            .get(key)
            .or_else(|| item.map(|v| &*v.node))
            .ok_or_else(|| missing(snapshot, key))?;
        relevant.insert(key);
        if let Some(master) = node.master.as_deref() {
            relevant.insert(master);
        }
        chain.push(node);
        at = item.and_then(|v| v.parent.as_deref());
    }
    let relevant_note = |v: &Value| {
        v["page_id"].as_str().is_none_or(|p| p == page)
            && v["node_id"]
                .as_str()
                .is_none_or(|key| relevant.contains(key))
    };
    let touches = |key: &str| {
        let mut current = Some(key);
        while let Some(k) = current {
            if relevant.contains(k) {
                return true;
            }
            current = snapshot.scene.get(k).and_then(|v| v.parent.as_deref());
        }
        false
    };
    let recent: Vec<_> = snapshot.changes.iter().rev()
        .filter(|change| change.affected.iter().any(|key|touches(key)))
        .map(|change| json!({"revision":change.revision,"label":change.label,"yours":change.author==session})).collect();
    let mut layers = Vec::new();
    for n in chain.iter().take(12) {
        let overrides: Vec<_> = n
            .overrides
            .iter()
            .take(16)
            .map(|(path, fields)| {
                json!({
                    "path":path,"properties":fields.keys().take(16).collect::<Vec<_>>(),
                    "omitted":fields.len().saturating_sub(16)
                })
            })
            .collect();
        let bindings: Vec<_> = n.design.bindings.iter().take(16).collect();
        layers.push(json!({
            "id":n.id,"name":n.name,"kind":n.kind,
            "bounds":snapshot.scene.get(&n.id).map(|v|v.bounds),
            "layout":n.layout,"width_mode":n.width_mode,"height_mode":n.height_mode,
            "master":n.master,"component":n.component,
            "overrides":overrides,"overrides_omitted":n.overrides.len().saturating_sub(16),
            "bindings":bindings,"bindings_omitted":n.design.bindings.len().saturating_sub(16),
            "styles":n.design.styles
        }));
    }
    Ok(json!({
        "document_id":doc.id,"revision":doc.revision,"page_id":page,
        "focus":id,"root":chain.last().map(|n|&n.id),"layers":layers,
        "ancestors_omitted":chain.len().saturating_sub(12),
        "recent_changes":recent.iter().take(5).collect::<Vec<_>>(),
        "changes_omitted":recent.len().saturating_sub(5),
        "directions":direction::list(doc).iter().filter(|v| relevant_note(v)).collect::<Vec<_>>(),
        "design_guidance":direction::guidance(doc).iter().filter(|v| relevant_note(v)).collect::<Vec<_>>(),
        "next_ancestor":chain.get(12).map(|n|&n.id),
        "more":"Use inspect or Get(id) on the layer or master. Continue focus at next_ancestor."
    }))
}
