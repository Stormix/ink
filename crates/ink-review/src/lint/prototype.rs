//! Recorded interactions use the player. Reachability considers both outcomes of a condition.

use super::{Coverage, Finding, Report};
use ink_model::{Action, Document, HELD, Recording, Wants, is_trigger};
use ink_scene::{Scene, play, visit_prototype_actions};
use std::collections::{BTreeMap, BTreeSet};

type Screens = BTreeSet<String>;

pub fn check(doc: &Document, starts: &[String], report: &mut Report) {
    let starts: Screens = if starts.is_empty() {
        doc.beginnings().into_iter().map(|start| start.id).collect()
    } else {
        starts.iter().cloned().collect()
    };
    let tests = play::recorded(doc);
    let needed = !starts.is_empty() || !tests.is_empty();
    let scene = if needed {
        ink_scene::resolve(doc)
    } else {
        Scene::default()
    };
    if needed && scene.items.is_empty() && !doc.roots.is_empty() {
        for check in ["prototype.reachability", "prototype.tests"] {
            report.coverage.push(Coverage {
                check: check.into(),
                skipped: Some("Ink couldn’t lay out the prototype screens".into()),
            });
        }
        return;
    }
    let skipped = reachability(doc, &scene, starts, &tests, report).err();
    report.coverage.push(Coverage {
        check: "prototype.reachability".into(),
        skipped,
    });

    let count = doc
        .roots
        .iter()
        .filter_map(|id| doc.nodes.get(id)?.own_tests())
        .map(|value| value.as_object().map_or(1, |tests| tests.len()))
        .sum::<usize>();
    let skipped = if count > tests.len() {
        Some("Some recorded tests need a newer version of Ink".into())
    } else if tests.is_empty() {
        Some("The document has no recorded tests".into())
    } else {
        None
    };
    for (start, name, test) in tests {
        let verdict = play::replay(doc, &scene, start, &name, &test);
        if !verdict.passed {
            report.findings.push(Finding {
                rule: "prototype.test_failed".into(),
                id: start.into(),
                property: "design.prototype.tests".into(),
                theme: doc.theme_at(start),
                interaction: name,
                message: play::words(&verdict, doc),
                magnitude: 1.,
                ..Default::default()
            });
        }
    }
    report.coverage.push(Coverage {
        check: "prototype.tests".into(),
        skipped,
    });
}

#[derive(Default)]
struct Links(BTreeMap<String, Screens>);

impl Links {
    fn add(&mut self, from: &str, to: &str) {
        self.0.entry(from.into()).or_default().insert(to.into());
    }

    fn connect(&mut self, a: &str, b: &str) {
        self.add(a, b);
        self.add(b, a);
    }

    fn walk(&self, starts: &Screens) -> Screens {
        let mut reached = starts.clone();
        let mut pending: Vec<_> = starts.iter().collect();
        while let Some(id) = pending.pop() {
            for to in self.0.get(id).into_iter().flatten() {
                if reached.insert(to.clone()) {
                    pending.push(to);
                }
            }
        }
        reached
    }
}

#[derive(Default)]
struct Flow {
    // A link in either direction or a recorded destination identifies the intended flow.
    intended: Links,
    playable: Links,
    overlays: Links,
    openers: Links,
    navigates: Screens,
    back: Screens,
    closes: Screens,
    toggles: Links,
    // An overlay can open from different controls with different dismissal settings.
    persistent: BTreeMap<(String, String, String), bool>,
}

impl Flow {
    fn discover(&mut self, doc: &Document, scene: &Scene, starts: &Screens) -> Result<(), String> {
        let mut pending = starts.clone();
        for item in &scene.items {
            let node = &item.node;
            if node.design.interactions.is_empty() && !node.design.prototype.contains_key("tie") {
                continue;
            }
            let Some(from) = play::screen_of(scene, &node.id) else {
                continue;
            };
            if doc.is_component(&from) || !doc.nodes.contains_key(&from) {
                continue;
            }
            // A hidden button still tells us which screen was meant to be reachable.
            if !item.visible {
                for target in node.targets() {
                    if target.wants == Wants::Screen && doc.is_screen(&target.to) {
                        self.intended.connect(&from, &target.to);
                    }
                }
            }
            pending.insert(from);
        }
        let mut visited = Screens::new();
        while let Some(from) = pending.pop_first() {
            if !visited.insert(from.clone()) {
                continue;
            }
            visit_prototype_actions(doc, &from, |node, trigger, action| {
                if !is_trigger(trigger) {
                    return;
                }
                let (to, overlay) = match action {
                    Action::Close {} => {
                        self.closes.insert(from.clone());
                        return;
                    }
                    Action::Back {} => {
                        self.back.insert(from.clone());
                        return;
                    }
                    Action::Go { to, .. } => (to, None),
                    Action::Open(sheet) | Action::Toggle(sheet) => {
                        if matches!(action, Action::Toggle(_)) {
                            self.toggles.add(&from, &sheet.to);
                        }
                        if sheet.to == from {
                            return;
                        }
                        (&sheet.to, Some(sheet))
                    }
                    Action::When(_) | Action::Set(_) | Action::Change { .. } => return,
                };
                if !doc.is_screen(to) {
                    return;
                }
                self.intended.connect(&from, to);
                if !play::shows(scene, to) {
                    return;
                }
                self.playable.add(&from, to);
                pending.insert(to.clone());
                if let Some(sheet) = overlay {
                    self.opened(&from, sheet, &node.id, trigger);
                } else {
                    self.navigates.insert(from.clone());
                }
            })?;
        }
        Ok(())
    }

    fn opened(&mut self, from: &str, sheet: &ink_model::Overlay, layer: &str, trigger: &str) {
        self.overlays.add(from, &sheet.to);
        self.openers.add(&sheet.to, from);
        if !sheet.is_dismissed_outside() && !HELD.contains(&trigger) {
            let key = (
                from.to_owned(),
                sheet.to.clone(),
                format!("{layer}:{trigger}"),
            );
            *self.persistent.entry(key).or_default() |= sheet.dim;
        }
    }

    fn check_exits(
        &self,
        doc: &Document,
        starts: &Screens,
        reached: &Screens,
        report: &mut Report,
    ) {
        // Navigation clears the whole stack. Closing a nested sheet only removes that sheet.
        let navigates = self.openers.walk(&self.navigates);
        let back = self.openers.walk(&self.back);
        let no_history = self.overlays.walk(starts);
        let toggles =
            |id: &str, to: &str| self.toggles.0.get(id).is_some_and(|ids| ids.contains(to));
        for ((from, to, interaction), dim) in &self.persistent {
            if !reached.contains(from)
                || self.closes.contains(to)
                || navigates.contains(to)
                || back.contains(to) && !no_history.contains(from)
                || toggles(to, to)
                || !dim && (toggles(from, to) || self.closes.contains(from))
            {
                continue;
            }
            report.findings.push(Finding {
                rule: "prototype.no_exit".into(),
                id: to.clone(),
                property: "design.interactions".into(),
                theme: doc.theme_at(to),
                interaction: interaction.clone(),
                message: "Add a close action to this overlay or let a click outside close it"
                    .into(),
                magnitude: 1.,
                ..Default::default()
            });
        }
    }
}

fn reachability(
    doc: &Document,
    scene: &Scene,
    mut starts: Screens,
    tests: &[(&str, String, Recording)],
    report: &mut Report,
) -> Result<(), String> {
    if starts.is_empty() {
        return Err("Set a starting point to check which screens the prototype can reach".into());
    }
    let invalid = starts.iter().find(|id| !play::shows(scene, id)).cloned();
    if invalid.is_some() {
        starts.retain(|id| play::shows(scene, id));
    }
    let mut flow = Flow::default();
    for (from, _, recording) in tests {
        if play::shows(scene, from) && doc.is_screen(&recording.ends.to) {
            flow.intended.connect(from, &recording.ends.to);
        }
    }
    flow.discover(doc, scene, &starts)?;
    let reached = flow.playable.walk(&starts);
    for id in flow.intended.walk(&starts).difference(&reached) {
        let message = if play::shows(scene, id) {
            "No starting point in this flow leads to this screen. Add a link to it"
        } else {
            "The player can’t show this screen. Make it visible and check its size"
        };
        report.findings.push(Finding {
            rule: "prototype.unreachable".into(),
            id: id.clone(),
            property: "design.interactions".into(),
            theme: doc.theme_at(id),
            message: message.into(),
            magnitude: 1.,
            ..Default::default()
        });
    }
    flow.check_exits(doc, &starts, &reached, report);
    if let Some(id) = invalid {
        return Err(format!(
            "Choose a visible frame as the starting point. Ink can’t play {id}"
        ));
    }
    Ok(())
}
