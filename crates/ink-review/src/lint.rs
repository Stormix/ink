//! Design checks on a private snapshot. Measurements never participate in a finding's identity.

pub mod components;
pub mod prototype;
pub mod tokens;

use std::collections::{BTreeMap, BTreeSet};

use ink_model::{Document, Kind, Term, Theme};
use ink_scene::{
    Scene,
    film::{
        Cancel,
        checks::{self, CheckLimits, CheckOptions, Measured, Role},
    },
};
use serde::{Deserialize, Serialize};
pub use tokens::Fix;

use crate::layout::{self, Problem};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    pub check: String,
    pub skipped: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub findings: usize,
    pub coverage: Vec<Coverage>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    New,
    Worsened,
    #[default]
    Existing,
    Resolved,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub rule: String,
    /// Expanded IDs retain the instance path.
    pub id: String,
    pub property: String,
    pub theme: Theme,
    pub interaction: String,
    pub message: String,
    /// Higher is worse within a rule, e.g. pixels past an edge or a contrast shortfall.
    pub magnitude: f32,
    pub status: Status,
    pub fix: Option<Fix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<components::Suggestion>,
}

impl Finding {
    fn key(&self) -> (&str, &str, &str, &Theme, &str) {
        (
            &self.rule,
            &self.id,
            &self.property,
            &self.theme,
            &self.interaction,
        )
    }

    fn check(&self) -> &str {
        match self.rule.as_str() {
            "prototype.no_exit" | "prototype.unreachable" => "prototype.reachability",
            "prototype.test_failed" => "prototype.tests",
            "layout.hidden" | "layout.clipped" | "layout.overflow" | "layout.text_overflow" => {
                "layout"
            }
            rule => rule,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub coverage: Vec<Coverage>,
}

impl Report {
    pub fn summary(&self) -> Summary {
        Summary {
            findings: self
                .findings
                .iter()
                .filter(|f| f.status != Status::Resolved)
                .count(),
            coverage: self.coverage.clone(),
        }
    }

    fn record(&mut self, check: &str, skipped: Option<String>) {
        if let Some(entry) = self.coverage.iter_mut().find(|c| c.check == check) {
            if let Some(reason) = skipped {
                match &mut entry.skipped {
                    Some(previous) if previous != &reason => {
                        previous.push_str(". ");
                        previous.push_str(&reason);
                    }
                    None => entry.skipped = Some(reason),
                    _ => {}
                }
            }
        } else {
            self.coverage.push(Coverage {
                check: check.into(),
                skipped,
            });
        }
    }

    pub fn compared(&self, before: &Report) -> Report {
        let mut baseline: BTreeMap<_, _> = before
            .findings
            .iter()
            .filter(|f| f.status != Status::Resolved)
            .map(|f| (f.key(), f))
            .collect();
        let mut compared = self.clone();
        for (finding, current) in self.findings.iter().zip(&mut compared.findings) {
            current.status = match baseline.remove(&finding.key()) {
                None => Status::New,
                Some(old) if current.magnitude > old.magnitude => Status::Worsened,
                Some(_) => Status::Existing,
            };
        }
        for old in baseline.into_values() {
            // A partial scan can't show that a previously failing layer now passes.
            if self
                .coverage
                .iter()
                .any(|c| c.skipped.is_some() && (c.check == old.check() || c.check == "scene"))
            {
                continue;
            }
            compared.findings.push(Finding {
                status: Status::Resolved,
                fix: None,
                ..old.clone()
            });
        }
        compared.findings.sort_by_key(|f| f.status);
        compared
    }
}

/// A selection can span pages. Resolve them separately so artwork on another page
/// cannot end up behind text in a contrast sample.
pub fn check(doc: &Document, roots: &[String], starts: &[String]) -> Report {
    check_with_cancel(doc, roots, starts, &Cancel::default())
}

pub fn check_with_cancel(
    doc: &Document,
    roots: &[String],
    starts: &[String],
    cancel: &Cancel,
) -> Report {
    scan(doc, roots, starts, cancel, None)
}

/// Review samples motion and keeps the precise moment for each preview. Ordinary
/// lint and responsive captures keep their single-frame contract.
pub fn review(
    doc: &Document,
    roots: &[String],
    cancel: &Cancel,
) -> (Report, BTreeMap<String, f64>) {
    let mut moments = BTreeMap::new();
    let report = scan(doc, roots, &[], cancel, Some(&mut moments));
    (report, moments)
}

fn scan(
    doc: &Document,
    roots: &[String],
    starts: &[String],
    cancel: &Cancel,
    mut motion: Option<&mut BTreeMap<String, f64>>,
) -> Report {
    let mut report = Report::default();
    let mut themes = BTreeMap::new();
    let mut by_page = BTreeMap::<&str, Vec<String>>::new();
    for root in roots {
        if let Some(page) = doc.page_of(root) {
            by_page.entry(page).or_default().push(root.clone());
        } else {
            report.record("scene", Some(format!("Layer {root} no longer exists")));
        }
    }
    for page in &doc.pages {
        if cancel.is_cancelled() {
            report.record("scene", Some("Check cancelled".into()));
            return report;
        }
        let selected = by_page
            .get(page.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or_default();
        if !roots.is_empty() && selected.is_empty() {
            continue;
        }
        let Ok(view) = doc.page_view(&page.id) else {
            continue;
        };
        if view.roots.is_empty() {
            continue;
        }
        let resolved = ink_scene::resolve(&view);
        inspect(
            &view,
            &resolved,
            selected,
            &mut themes,
            &mut report,
            cancel,
            motion.as_deref_mut(),
        );
    }
    finish(doc, roots, starts, themes, report)
}

/// Inspect an already resolved page or responsive variant, without rebuilding its layout.
pub fn scene(doc: &Document, scene: &Scene, roots: &[String]) -> Report {
    let mut report = Report::default();
    let mut themes = BTreeMap::new();
    inspect(
        doc,
        scene,
        roots,
        &mut themes,
        &mut report,
        &Cancel::default(),
        None,
    );
    let top: Vec<_>;
    let roots = if roots.is_empty() {
        top = scene
            .items
            .iter()
            .filter(|i| i.parent.is_none())
            .map(|i| i.node.id.clone())
            .collect();
        if top.is_empty() {
            return report;
        }
        &top
    } else {
        roots
    };
    finish(doc, roots, &[], themes, report)
}

fn finish(
    doc: &Document,
    roots: &[String],
    starts: &[String],
    themes: BTreeMap<String, Theme>,
    mut report: Report,
) -> Report {
    report.record("reference.invalid", None);
    for issue in doc.design_issues() {
        report.findings.push(Finding {
            rule: "reference.invalid".into(),
            id: issue.id,
            property: issue.property,
            interaction: issue.interaction,
            message: issue.message,
            ..Finding::default()
        });
    }
    components::check(doc, &themes, &mut report);
    tokens::check(doc, roots, &mut report);
    prototype::check(doc, starts, &mut report);
    report.findings.retain_mut(|f| {
        if let Some(theme) = themes.get(&f.id) {
            if f.theme.is_empty() {
                f.theme.clone_from(theme);
            }
            true
        } else {
            roots.is_empty()
        }
    });
    report.findings.sort_by(|a, b| {
        // Keep actionable regressions ahead of repeated optional token bindings.
        let priority = |f: &Finding| f.rule.starts_with("token_") || f.rule == "spacing_off_scale";
        priority(a)
            .cmp(&priority(b))
            .then_with(|| a.key().cmp(&b.key()))
    });
    report.findings.dedup_by(|a, b| a.key() == b.key());
    report
}

const MINIMUM: &str = "size/target/min";

fn inspect(
    doc: &Document,
    scene: &Scene,
    roots: &[String],
    themes: &mut BTreeMap<String, Theme>,
    report: &mut Report,
    cancel: &Cancel,
    mut motion: Option<&mut BTreeMap<String, f64>>,
) {
    if scene.items.is_empty() && !doc.roots.is_empty() {
        report.record(
            "scene",
            Some("Unable to resolve the layers on this page".into()),
        );
        return;
    }
    let chosen: BTreeSet<_> = roots.iter().map(String::as_str).collect();
    let default_theme = doc.design.base_theme();
    let mut inherited = BTreeMap::<&str, Theme>::new();
    let mut has_text = false;
    let mut missing_minimum = !doc.design.variables.contains_key(MINIMUM);
    for item in &scene.items {
        let node = &item.node;
        let mut theme = item
            .parent
            .as_deref()
            .and_then(|p| inherited.get(p))
            .unwrap_or(&default_theme)
            .clone();
        theme.extend(node.design.theme.clone());
        inherited.insert(&node.id, theme.clone());
        if !chosen.is_empty()
            && !chosen.contains(node.id.as_str())
            && !item.parent.as_ref().is_some_and(|p| themes.contains_key(p))
        {
            continue;
        }
        themes.insert(node.id.clone(), theme.clone());
        if !item.visible {
            continue;
        }
        has_text |= node.kind == Kind::Text;
        for trigger in [ink_model::CLICK, ink_model::PRESS, ink_model::DROP] {
            let Some(actions) = node
                .design
                .interactions
                .get(trigger)
                .and_then(|i| i.known())
            else {
                continue;
            };
            if actions.actions.is_empty() {
                continue;
            }
            let Ok(Term::Number(min)) = doc.design.resolve(MINIMUM, &theme) else {
                missing_minimum = true;
                continue;
            };
            if *min <= 0. || doc.design.variables[MINIMUM].unitless {
                missing_minimum = true;
                continue;
            }
            let size = item.local.width.min(item.local.height);
            if size < *min {
                report.findings.push(Finding {
                    rule: "target.small".into(),
                    id: node.id.clone(),
                    property: "size".into(),
                    interaction: trigger.into(),
                    magnitude: *min - size,
                    message: format!(
                        "{} is {:.1} × {:.1} px. The minimum is {min} px.",
                        node.name, item.local.width, item.local.height
                    ),
                    ..Finding::default()
                });
            }
        }
    }
    report.record(
        "target.small",
        missing_minimum
            .then(|| format!("Define {MINIMUM} as a positive length to check interactive targets")),
    );
    report.record("layout", None);
    for issue in layout::check(scene, |i| {
        chosen.is_empty() || chosen.contains(i.node.id.as_str())
    }) {
        let (rule, label) = match issue.kind {
            Problem::Hidden => ("layout.hidden", "is fully clipped"),
            Problem::Clipped => ("layout.clipped", "is clipped"),
            Problem::Overflow if issue.by.is_none() => {
                ("layout.overflow", "needs more room for its grid columns")
            }
            Problem::Overflow => ("layout.overflow", "extends outside its frame"),
            Problem::TextOverflow => ("layout.text_overflow", "needs more room for text"),
        };
        let past = issue.past.or_else(|| {
            Some(layout::distances(
                scene.get(&issue.id)?,
                scene.get(issue.by.as_deref()?)?,
            ))
        });
        let magnitude = past.unwrap_or_default().into_iter().fold(0., f32::max);
        let mut message = format!("{} {label}", issue.name);
        if magnitude > 0. {
            message.push_str(&format!(" · {magnitude:.1} px"));
        }
        report.findings.push(Finding {
            rule: rule.into(),
            id: issue.id,
            property: match issue.by {
                Some(id) => format!("bounds.{id}"),
                None if issue.kind == Problem::Overflow => "layout.tracks".into(),
                None => "text".into(),
            },
            message,
            magnitude,
            ..Finding::default()
        });
    }
    report.record("contrast.low", None);
    if !has_text {
        return;
    }
    let ids: Vec<_> = roots.iter().map(String::as_str).collect();
    let options = CheckOptions {
        flashing: false,
        reduced_motion: false,
        at_ms: if motion.is_some() { vec![] } else { vec![0.] },
        ..CheckOptions::default()
    };
    match checks::check_motion(
        doc,
        scene,
        &ids,
        &options,
        &CheckLimits::default(),
        cancel,
        &|_, _| {},
    ) {
        Err(err) => report.record("contrast.low", Some(err.to_string())),
        Ok(result) => {
            if !result.skipped.is_empty() {
                report.record("contrast.low", Some(result.skipped.join(". ")));
            }
            for finding in result.findings {
                let Some(layer) = finding.layers.iter().find(|l| l.role == Role::Subject) else {
                    continue;
                };
                if let Measured::Contrast { ratio, needed, .. } = finding.measured {
                    if let Some(times) = &mut motion {
                        times.insert(layer.id.clone(), finding.worst_ms);
                    }
                    report.findings.push(Finding {
                        rule: "contrast.low".into(),
                        id: layer.id.clone(),
                        property: "text.fill".into(),
                        magnitude: needed - ratio,
                        message: if motion.is_some() {
                            format!(
                                "{} · {:.2}:1 · {needed}:1 required",
                                layer.name,
                                (ratio * 100.).floor() / 100.
                            )
                        } else {
                            format!("{} · {needed} to 1 required", finding.title)
                        },
                        ..Finding::default()
                    });
                }
            }
        }
    }
}
