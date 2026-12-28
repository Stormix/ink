//! Names classes and writes the page. A component gets one class per layer with what all of its
//! instances share, and an instance adds what it changes.

use super::{
    CodeOptions, CodeReport, CodeStyle, El, Inside, Reused,
    rules::{Decl, State, Utility},
};
use crate::svg::escape;
use ink_model::Document;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write,
};

pub struct Sheet {
    /// Custom properties and the themes that change them.
    pub variables: String,
    /// The same colours under Tailwind's names.
    pub tailwind: String,
    /// The theme the layers are in: attribute, value and whether it is the first of its axis.
    pub theme: Vec<(String, String, bool)>,
    pub title: String,
}

const TAILWIND: &str = "https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4";

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 40 {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    match out.chars().next() {
        None => "layer".into(),
        Some(first) if first.is_ascii_digit() => format!("l-{out}"),
        Some(_) => out.into(),
    }
}

/// What a component is called, with the values that set a variant apart from the first one.
fn component_name(document: &Document, id: &str) -> String {
    let own = document.nodes.get(id).map(|node| node.name.trim());
    let own = own.filter(|name| !name.is_empty()).unwrap_or(id);
    let Some((_, family)) = document.family_of(id) else {
        return own.into();
    };
    let mut name = family.name.clone();
    for property in &family.properties {
        let value = family.variants.get(id).and_then(|choice| choice.get(&property.name));
        if let Some(value) = value.filter(|value| property.values.first() != Some(value)) {
            name.push(' ');
            name.push_str(value);
        }
    }
    name
}

/// A component and the path of a layer below its instance, which is empty for the instance itself.
type Key = (String, String);

/// A layer of a component, over all of its instances.
struct Group {
    class: String,
    /// What every instance has.
    shared: Vec<Decl>,
    name: String,
    members: usize,
}

struct Rule {
    class: String,
    /// The class of the instance the element is in, when it is not the instance itself.
    scope: Option<String>,
    decls: Vec<Decl>,
}

struct Writer<'a> {
    style: CodeStyle,
    groups: BTreeMap<Key, Group>,
    used: BTreeSet<String>,
    /// The next number to try after each name.
    next: HashMap<String, usize>,
    /// Classes by name, scope and declarations.
    known: BTreeMap<(String, Option<String>, String), String>,
    rules: Vec<Rule>,
    tags: BTreeSet<&'static str>,
    tops: Vec<String>,
    sheet: &'a Sheet,
    page: bool,
    /// Components with a state written, by ID.
    states: BTreeSet<(String, State)>,
}

fn each<'a>(el: &'a El, visit: &mut impl FnMut(&'a El)) {
    visit(el);
    if let Inside::Layers { layers, .. } = &el.inside {
        for layer in layers {
            each(layer, visit);
        }
    }
}

fn print(decls: &[Decl]) -> String {
    let mut out = String::new();
    for decl in decls {
        let _ = write!(out, "{:?}|{}:{};", decl.state, decl.property, decl.value);
    }
    out
}

impl Writer<'_> {
    fn unique(&mut self, base: &str) -> String {
        let count = self.next.entry(base.to_owned()).or_insert(1);
        loop {
            let name = match *count {
                1 => base.to_owned(),
                count => format!("{base}-{count}"),
            };
            *count += 1;
            if self.used.insert(name.clone()) {
                return name;
            }
        }
    }

    /// A class for some declarations. The same ones under the same name share it.
    fn class(&mut self, base: &str, scope: Option<String>, decls: Vec<Decl>) -> String {
        let key = (base.to_owned(), scope.clone(), print(&decls));
        if let Some(class) = self.known.get(&key) {
            return class.clone();
        }
        let class = self.unique(base);
        self.known.insert(key, class.clone());
        self.rules.push(Rule {
            class: class.clone(),
            scope,
            decls,
        });
        class
    }

    fn scope(&self, el: &El) -> Option<String> {
        let part = el.part.as_ref().filter(|part| !part.path.is_empty())?;
        let root = self.groups.get(&(part.component.clone(), String::new()))?;
        Some(root.class.clone())
    }

    /// The classes and inline style of an element.
    fn dress(&mut self, el: &El, top: bool) -> (Vec<String>, String) {
        let key = el.part.as_ref().map(|part| (part.component.clone(), part.path.clone()));
        let group = key.as_ref().and_then(|key| self.groups.get(key));
        let own: Vec<Decl> = match group {
            Some(group) => {
                let own = el.rules.iter().filter(|decl| !group.shared.contains(decl));
                own.cloned().collect()
            }
            None => el.rules.clone(),
        };
        // The class, whether it has styles and whether Tailwind can write any of them.
        let shared = group.map(|group| {
            let applies = group.shared.iter().any(|decl| decl.class().is_some());
            (group.class.clone(), !group.shared.is_empty(), applies)
        });
        let scope = self.scope(el);
        let is_root = el.part.as_ref().is_some_and(|part| part.path.is_empty());
        if let Some(part) = &el.part {
            for decl in el.rules.iter().filter(|decl| decl.state != State::Rest) {
                self.states.insert((part.component.clone(), decl.state));
            }
        }
        let mut classes = Vec::new();
        let mut style = String::new();
        match self.style {
            CodeStyle::Css => {
                if let Some((class, styled, _)) = &shared
                    && (*styled || is_root)
                {
                    classes.push(class.clone());
                }
                if !own.is_empty() || (top && classes.is_empty()) {
                    let base = match &shared {
                        Some((class, ..)) => format!("{class}-alt"),
                        None => slug(&el.name),
                    };
                    classes.push(self.class(&base, scope, own));
                }
                if top && let Some(class) = classes.first() {
                    self.tops.push(class.clone());
                }
            }
            CodeStyle::Tailwind => {
                let mut inner = false;
                if is_root {
                    let instance = el.part.as_ref().map(|part| part.instance.as_str());
                    each(el, &mut |layer| {
                        let same = layer.part.as_ref().map(|part| part.instance.as_str()) == instance;
                        let held = layer.rules.iter().any(|decl| decl.state != State::Rest);
                        inner |= same && held && layer.id != el.id;
                    });
                }
                if let Some((class, _, applies)) = &shared {
                    if inner {
                        classes.push(format!("group/{class}"));
                    }
                    if *applies {
                        classes.push(class.clone());
                    }
                }
                for decl in &own {
                    match utility(decl, scope.as_deref()) {
                        Some(class) => classes.push(class),
                        None => {
                            let _ = write!(style, "{}:{};", decl.property, decl.value);
                        }
                    }
                }
            }
        }
        (classes, style)
    }

    fn element(&mut self, el: &El, depth: usize, top: bool, out: &mut String) {
        let (classes, style) = self.dress(el, top);
        self.tags.insert(el.tag);
        let pad = "  ".repeat(depth);
        let _ = write!(out, "{pad}<{}", el.tag);
        if !classes.is_empty() {
            let _ = write!(out, " class=\"{}\"", escape(&classes.join(" ")));
        }
        if !style.is_empty() {
            let _ = write!(out, " style=\"{}\"", escape(&style));
        }
        for (name, value) in &el.attributes {
            let _ = write!(out, " {name}=\"{}\"", escape(value));
        }
        // A part to paste has no page around it to say which theme it is in.
        if top && !self.page {
            let chosen = self.sheet.theme.iter().filter(|(_, _, first)| !first);
            for (attribute, value, _) in chosen {
                let _ = write!(out, " {attribute}=\"{}\"", escape(value));
            }
        }
        out.push('>');
        match &el.inside {
            Inside::Text(text) | Inside::Markup(text) => out.push_str(text),
            Inside::Layers {
                under,
                layers,
                over,
            } => {
                if under.is_empty() && layers.is_empty() && over.is_empty() {
                    let _ = writeln!(out, "</{}>", el.tag);
                    return;
                }
                out.push('\n');
                if !under.is_empty() {
                    let _ = writeln!(out, "{pad}  {under}");
                }
                for layer in layers {
                    self.element(layer, depth + 1, false, out);
                }
                if !over.is_empty() {
                    let _ = writeln!(out, "{pad}  {over}");
                }
                out.push_str(&pad);
            }
        }
        let _ = writeln!(out, "</{}>", el.tag);
    }

    /// Margins and the looks of buttons and links that a browser adds by itself.
    fn base(&self) -> String {
        if self.tops.is_empty() {
            return String::new();
        }
        let mut tops = self.tops.clone();
        tops.dedup();
        let scopes: Vec<_> = tops.iter().map(|class| format!(".{class}, .{class} *")).collect();
        let all = format!(":where({})", scopes.join(", "));
        let mut out = format!("{all} {{\n  box-sizing: border-box;\n  margin: 0;\n}}\n");
        if self.tags.contains("button") {
            let _ = writeln!(
                out,
                "{all}:where(button) {{\n  appearance: none;\n  border: 0;\n  padding: 0;\n  \
                 background: none;\n  font: inherit;\n  color: inherit;\n  text-align: inherit;\n  \
                 cursor: pointer;\n}}"
            );
        }
        if self.tags.contains("a") {
            let _ = writeln!(
                out,
                "{all}:where(a) {{\n  color: inherit;\n  text-decoration: none;\n}}"
            );
        }
        out
    }

    fn stylesheet(&self) -> String {
        let mut out = String::new();
        for rule in &self.rules {
            for (state, pseudo) in [
                (State::Rest, ""),
                (State::Hover, ":hover"),
                (State::Press, ":active"),
            ] {
                let mut decls = rule.decls.iter().filter(|decl| decl.state == state).peekable();
                if decls.peek().is_none() {
                    continue;
                }
                let selector = match (&rule.scope, state) {
                    (_, State::Rest) => format!(".{}", rule.class),
                    (Some(scope), _) => format!(".{scope}{pseudo} .{}", rule.class),
                    (None, _) => format!(".{}{pseudo}", rule.class),
                };
                let _ = writeln!(out, "{selector} {{");
                for decl in decls {
                    let _ = writeln!(out, "  {}: {};", decl.property, decl.value);
                }
                out.push_str("}\n");
            }
        }
        out
    }

    /// What every instance of a component shares, as classes made of Tailwind's.
    fn components(&self, order: &[Key]) -> String {
        let mut body = String::new();
        for key in order {
            let group = &self.groups[key];
            let scope = (!key.1.is_empty())
                .then(|| self.groups.get(&(key.0.clone(), String::new())))
                .flatten()
                .map(|root| root.class.as_str());
            let classes: Vec<_> = group
                .shared
                .iter()
                .filter_map(|decl| utility(decl, scope))
                .collect();
            if !classes.is_empty() {
                let _ = writeln!(body, "  .{} {{\n    @apply {};\n  }}", group.class, classes.join(" "));
            }
        }
        if body.is_empty() {
            String::new()
        } else {
            format!("@layer components {{\n{body}}}\n")
        }
    }
}

/// The Tailwind class of a declaration, with the variant for its state.
fn utility(decl: &Decl, scope: Option<&str>) -> Option<String> {
    let class = decl.class()?;
    let variant = match (decl.state, scope) {
        (State::Rest, _) => String::new(),
        (State::Hover, None) => "hover:".into(),
        (State::Press, None) => "active:".into(),
        (State::Hover, Some(scope)) => format!("group-hover/{scope}:"),
        (State::Press, Some(scope)) => format!("group-active/{scope}:"),
    };
    Some(format!("{variant}{class}"))
}

pub fn write(
    document: &Document,
    layers: Vec<El>,
    sheet: &Sheet,
    options: CodeOptions,
    report: &mut CodeReport,
) -> String {
    // Every layer of a component, in the order they first appear.
    let mut order: Vec<Key> = Vec::new();
    let mut members: BTreeMap<Key, Vec<&El>> = BTreeMap::new();
    for layer in &layers {
        each(layer, &mut |el| {
            if let Some(part) = &el.part {
                let key = (part.component.clone(), part.path.clone());
                if !members.contains_key(&key) {
                    order.push(key.clone());
                }
                members.entry(key).or_default().push(el);
            }
        });
    }
    let mut writer = Writer {
        style: options.style,
        groups: BTreeMap::new(),
        used: BTreeSet::new(),
        next: HashMap::new(),
        known: BTreeMap::new(),
        rules: Vec::new(),
        tags: BTreeSet::new(),
        tops: Vec::new(),
        sheet,
        page: options.page,
        states: BTreeSet::new(),
    };
    let mut names: BTreeMap<&str, String> = BTreeMap::new();
    for key in &order {
        let all = &members[key];
        let first = all[0];
        // An embedded image is too long to be worth sharing.
        let shared: Vec<Decl> = first
            .rules
            .iter()
            .filter(|decl| !matches!(decl.utility, Utility::Inline))
            .filter(|decl| all.iter().all(|el| el.rules.contains(decl)))
            .cloned()
            .collect();
        let name = names
            .entry(key.0.as_str())
            .or_insert_with(|| component_name(document, &key.0))
            .clone();
        let root = writer.groups.get(&(key.0.clone(), String::new()));
        let scope = root.filter(|_| !key.1.is_empty()).map(|root| root.class.clone());
        let base = match &scope {
            Some(root) => format!("{root}-{}", slug(&first.name)),
            None if key.1.is_empty() => slug(&name),
            None => format!("{}-{}", slug(&name), slug(&first.name)),
        };
        let class = writer.unique(&base);
        if options.style == CodeStyle::Css && !shared.is_empty() {
            writer.rules.push(Rule {
                class: class.clone(),
                scope,
                decls: shared.clone(),
            });
        }
        let group = Group {
            class,
            shared,
            name,
            members: all.len(),
        };
        writer.groups.insert(key.clone(), group);
    }

    let mut markup = String::new();
    for layer in &layers {
        writer.element(layer, 0, true, &mut markup);
    }
    for key in order.iter().filter(|key| key.1.is_empty()) {
        let group = &writer.groups[key];
        report.components.push(Reused {
            id: key.0.clone(),
            name: group.name.clone(),
            class: group.class.clone(),
            instances: group.members,
            hover: writer.states.contains(&(key.0.clone(), State::Hover)),
            press: writer.states.contains(&(key.0.clone(), State::Press)),
        });
    }

    let (kind, styles) = match options.style {
        CodeStyle::Css => {
            let body = if options.page { "body {\n  margin: 0;\n}\n" } else { "" };
            let parts = [
                sheet.variables.clone(),
                body.into(),
                writer.base(),
                writer.stylesheet(),
            ];
            ("", parts)
        }
        CodeStyle::Tailwind => (
            " type=\"text/tailwindcss\"",
            [
                sheet.tailwind.clone(),
                sheet.variables.clone(),
                writer.components(&order),
                String::new(),
            ],
        ),
    };
    let styles: Vec<_> = styles.into_iter().filter(|part| !part.is_empty()).collect();
    let styles = match styles.join("\n") {
        styles if styles.is_empty() => String::new(),
        styles => format!("<style{kind}>\n{styles}</style>\n"),
    };
    if !options.page {
        return format!("{styles}{markup}");
    }
    let theme: String = sheet
        .theme
        .iter()
        .map(|(attribute, value, _)| format!(" {attribute}=\"{}\"", escape(value)))
        .collect();
    let script = match options.style {
        CodeStyle::Css => String::new(),
        CodeStyle::Tailwind => format!("<script src=\"{TAILWIND}\"></script>\n"),
    };
    format!(
        "<!doctype html>\n<html lang=\"en\"{theme}>\n<head>\n<meta charset=\"utf-8\">\n<meta \
         name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{}</title>\n\
         {script}{styles}</head>\n<body>\n{markup}</body>\n</html>\n",
        escape(&sheet.title)
    )
}
