//! Variables and styles as a design token file, in the format of the Design Tokens Community Group.
//!
//! Names split into groups at each slash. The format has no themes of its own, so other themes'
//! values and names it cannot hold go in `$extensions`, under `ink`. Other tools read the default
//! values and ignore the rest.

use super::css::{Import, unitless};
use super::*;
use serde_json::json;

const OWN: &str = "ink";
const LARGEST: usize = 8 * 1024 * 1024;

type Map = serde_json::Map<String, Value>;

/// The place of each name in the file. A token that is also a group is the group's `$root`.
fn places<'a>(names: impl Iterator<Item = &'a String>) -> BTreeMap<&'a str, Vec<String>> {
    let clean = |part: &str| {
        let part = part.trim().replace(['{', '}', '.'], "-");
        let part = part.trim_start_matches('$');
        if part.is_empty() { "token".into() } else { part.to_owned() }
    };
    let mut taken = BTreeSet::new();
    let mut out: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for name in names {
        let base: Vec<String> = name.split('/').map(clean).collect();
        let mut path = base.clone();
        let mut count = 2;
        while !taken.insert(path.clone()) {
            path.clone_from(&base);
            if let Some(last) = path.last_mut() {
                *last = format!("{last}-{count}");
            }
            count += 1;
        }
        out.insert(name, path);
    }
    let groups: BTreeSet<Vec<String>> = out
        .values()
        .flat_map(|path| (1..path.len()).map(|end| path[..end].to_vec()))
        .collect();
    for path in out.values_mut() {
        if groups.contains(path) {
            path.push("$root".into());
        }
    }
    out
}

fn put_token(file: &mut Map, path: &[String], token: Value) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    if rest.is_empty() {
        file.insert(first.clone(), token);
    } else if let Value::Object(group) = file.entry(first.clone()).or_insert_with(|| json!({})) {
        put_token(group, rest, token);
    }
}

fn color(code: &str) -> Value {
    let byte = |at: usize| {
        let digits = code.get(at..at + 2);
        digits.and_then(|digits| u8::from_str_radix(digits, 16).ok())
    };
    let part = |at| f64::from(byte(at).unwrap_or(0)) / 255.;
    let round = |value: f64| (value * 10_000.).round() / 10_000.;
    let mut out = json!({
        "colorSpace": "srgb",
        "components": [round(part(1)), round(part(3)), round(part(5))],
        "hex": code.get(..7).unwrap_or(code).to_lowercase(),
    });
    if code.len() == 9 {
        out["alpha"] = json!(round(part(7)));
    }
    out
}

/// A number as people wrote it, without the digits that 64 bits add.
fn plain(number: f32) -> Value {
    let number: f64 = number.to_string().parse().unwrap_or_default();
    if number.fract() == 0. && number.abs() < 1e15 {
        json!(number as i64)
    } else {
        json!(number)
    }
}

fn pixels(number: f32) -> Value {
    json!({ "value": plain(number), "unit": "px" })
}

/// Writes the document's variables and styles.
pub fn export(doc: &Document) -> String {
    let system = &doc.design;
    let usage = Usage::of(doc);
    // Styles share the file with variables, so theirs is a group of its own.
    let titles: Vec<(String, &Style)> = system
        .styles
        .iter()
        .map(|(name, style)| {
            let group = match style.kind {
                StyleKind::Text => "text styles",
                StyleKind::Effects => "effect styles",
            };
            (format!("{group}/{name}"), style)
        })
        .collect();
    let names = system.variables.keys().chain(titles.iter().map(|(title, _)| title));
    let places = places(names);
    let link = |name: &str| {
        let path = places.get(name).map(|path| path.join("."));
        json!(format!("{{{}}}", path.unwrap_or_default()))
    };
    let mut file = Map::new();
    for (name, variable) in &system.variables {
        let properties = usage.properties(name);
        let only = |wanted: &str| !properties.is_empty() && properties.iter().all(|p| *p == wanted);
        let bare = variable.kind == VariableKind::Number && unitless(system, &usage, name);
        let kind = match variable.kind {
            VariableKind::Color => "color",
            VariableKind::Number if only("font_weight") => "fontWeight",
            VariableKind::Number if bare => "number",
            VariableKind::Number => "dimension",
            VariableKind::Text if only("font_family") => "fontFamily",
            VariableKind::Text => "string",
            VariableKind::Boolean => "boolean",
        };
        let write = |term: &Term| match term {
            Term::Alias(target) => link(&target.alias),
            Term::Boolean(on) => json!(on),
            Term::Number(number) if bare => plain(*number),
            Term::Number(number) => pixels(*number),
            Term::Text(text) if variable.kind == VariableKind::Color => color(text),
            Term::Text(text) => json!(text),
        };
        let Some(first) = variable.values.first() else {
            continue;
        };
        let mut token = json!({ "$type": kind, "$value": write(&first.value) });
        let mut own = Map::new();
        let themes: Vec<Value> = variable.values[1..]
            .iter()
            .map(|entry| json!({ "theme": entry.theme, "value": write(&entry.value) }))
            .collect();
        if !themes.is_empty() {
            own.insert("values".into(), json!(themes));
        }
        finish(&mut token, own, name, &places[name.as_str()], &variable.description);
        put_token(&mut file, &places[name.as_str()], token);
    }
    for (title, style) in &titles {
        let place = &places[title.as_str()];
        let (mut token, own) = style_token(style, &link);
        finish(&mut token, own, title, place, &style.description);
        put_token(&mut file, place, token);
    }
    if !system.themes.is_empty() {
        let themes = json!({ "themes": system.themes, "theme": system.theme });
        file.insert("$extensions".into(), json!({ OWN: themes }));
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(file)).unwrap_or_default();
    text.push('\n');
    text
}

fn finish(token: &mut Value, mut own: Map, name: &str, place: &[String], description: &str) {
    if !description.is_empty() {
        token["$description"] = json!(description);
    }
    let read = place.iter().filter(|part| *part != "$root");
    if read.cloned().collect::<Vec<_>>().join("/") != name {
        own.insert("name".into(), json!(name));
    }
    if !own.is_empty() {
        token["$extensions"] = json!({ OWN: own });
    }
}

fn style_token(style: &Style, link: &dyn Fn(&str) -> Value) -> (Value, Map) {
    let bound = |path: &str| style.bindings.get(path).map(|name| link(name));
    let mut own = Map::new();
    match style.kind {
        StyleKind::Text => {
            let look = style.text.clone().unwrap_or_default();
            let or = |path: &str, value: Value| bound(path).unwrap_or(value);
            let mut value = json!({
                "fontFamily": or("font_family", json!(look.font_family)),
                "fontSize": or("font_size", pixels(look.font_size)),
                "fontWeight": or("font_weight", json!(look.font_weight)),
                "letterSpacing": or("typography.letter_spacing", pixels(look.letter_spacing)),
            });
            let height = look.line_height.map(plain);
            if let Some(height) = bound("typography.line_height").or(height) {
                value["lineHeight"] = height;
            }
            for (path, on) in [
                ("italic", look.italic),
                ("underline", look.underline),
                ("strikethrough", look.strikethrough),
            ] {
                if let Some(value) = bound(&format!("typography.{path}")) {
                    own.insert(path.into(), value);
                } else if on {
                    own.insert(path.into(), json!(true));
                }
            }
            (json!({ "$type": "typography", "$value": value }), own)
        }
        StyleKind::Effects => {
            let mut exact = true;
            let mut shadows = Vec::new();
            for (index, effect) in style.effects.iter().enumerate() {
                let (shadow, inset) = match &effect.kind {
                    EffectKind::DropShadow(shadow) => (shadow, false),
                    EffectKind::InnerShadow(shadow) => (shadow, true),
                    _ => {
                        exact = false;
                        continue;
                    }
                };
                exact &= effect.visible && shadow.opacity == 1. && shadow.blend == Blend::Normal;
                let or = |part: &str, value: Value| {
                    bound(&format!("{index}.{part}")).unwrap_or(value)
                };
                let mut value = json!({
                    "color": or("color", color(&shadow.color)),
                    "offsetX": or("x", pixels(shadow.x)),
                    "offsetY": or("y", pixels(shadow.y)),
                    "blur": or("blur", pixels(shadow.blur)),
                    "spread": or("spread", pixels(shadow.spread)),
                });
                if inset {
                    value["inset"] = json!(true);
                }
                shadows.push(value);
            }
            // The format has shadows only, in front to back order.
            shadows.reverse();
            if !exact {
                own.insert("effects".into(), json!(style.effects));
                own.insert("bindings".into(), json!(style.bindings));
            }
            (json!({ "$type": "shadow", "$value": shadows }), own)
        }
    }
}

// Reading

struct Token<'a> {
    path: String,
    kind: Option<String>,
    value: &'a Value,
    description: String,
    own: Option<&'a Map>,
}

impl Token<'_> {
    fn name(&self) -> String {
        let own = self.own.and_then(|own| own.get("name")?.as_str());
        own.map_or_else(|| self.path.replace('.', "/"), str::to_owned)
    }
}

fn collect<'a>(group: &'a Map, path: &str, kind: Option<&str>, out: &mut Vec<Token<'a>>) {
    let kind = group.get("$type").and_then(Value::as_str).or(kind);
    if let Some(value) = group.get("$value") {
        let own = group.get("$extensions").and_then(|own| own.get(OWN));
        let description = group.get("$description").and_then(Value::as_str);
        out.push(Token {
            path: path.strip_suffix(".$root").unwrap_or(path).to_owned(),
            kind: kind.map(str::to_owned),
            value,
            description: description.unwrap_or_default().to_owned(),
            own: own.and_then(Value::as_object),
        });
        return;
    }
    for (key, inner) in group {
        if let Value::Object(inner) = inner
            && (!key.starts_with('$') || key == "$root")
        {
            let path = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            collect(inner, &path, kind, out);
        }
    }
}

fn reference(value: &Value) -> Option<String> {
    let path = value.as_str()?.trim().strip_prefix('{')?.strip_suffix('}')?;
    let path = path.trim();
    let path = path.strip_suffix(".$root").unwrap_or(path);
    let path = path.strip_suffix(".$value").unwrap_or(path);
    Some(path.to_owned())
}

fn read_color(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return parse_color(text);
    }
    let parts: Vec<f64> = value
        .get("components")?
        .as_array()?
        .iter()
        .map(|part| part.as_f64().unwrap_or_default())
        .collect();
    let [a, b, c] = parts[..] else { return None };
    let alpha = value.get("alpha").and_then(Value::as_f64).unwrap_or(1.);
    let written = match value.get("colorSpace")?.as_str()? {
        "srgb" => {
            let [a, b, c] = [a, b, c].map(|part| part * 255.);
            format!("rgb({a} {b} {c} / {alpha})")
        }
        "hsl" => format!("hsl({a} {b}% {c}% / {alpha})"),
        space @ ("oklab" | "oklch") => format!("{space}({a} {b} {c} / {alpha})"),
        // Every other space comes with the nearest hex code.
        _ => {
            let mut code = parse_color(value.get("hex")?.as_str()?)?;
            if alpha < 1. {
                code.truncate(7);
                code.push_str(&format!("{:02X}", (alpha * 255.).round() as u8));
            }
            return Some(code);
        }
    };
    parse_color(&written)
}

/// A number and whether it had no unit.
fn read_number(value: &Value) -> Option<(f32, bool)> {
    let scale = |unit: &str| match unit {
        "" | "px" => Some(1.),
        "rem" | "em" => Some(16.),
        _ => None,
    };
    let (number, unit) = match value {
        Value::Number(number) => (number.as_f64()?, String::new()),
        Value::Object(map) => (
            map.get("value")?.as_f64()?,
            map.get("unit")?.as_str()?.to_owned(),
        ),
        Value::String(text) => {
            let text = text.trim();
            let split = text
                .find(|c: char| c.is_alphabetic() || c == '%')
                .unwrap_or(text.len());
            let (number, unit) = text.split_at(split);
            (number.trim().parse().ok()?, unit.to_owned())
        }
        _ => return None,
    };
    let number = number as f32 * scale(&unit)?;
    number.is_finite().then_some((number, unit.is_empty()))
}

fn read_weight(value: &Value) -> Option<f32> {
    let Some(name) = value.as_str() else {
        return value.as_f64().map(|weight| weight as f32);
    };
    let name = name.to_lowercase().replace([' ', '_'], "-");
    Some(match name.as_str() {
        "thin" | "hairline" => 100.,
        "extra-light" | "ultra-light" => 200.,
        "light" => 300.,
        "normal" | "regular" | "book" => 400.,
        "medium" => 500.,
        "semi-bold" | "demi-bold" => 600.,
        "bold" => 700.,
        "extra-bold" | "ultra-bold" => 800.,
        "black" | "heavy" => 900.,
        "extra-black" | "ultra-black" => 950.,
        other => return other.parse().ok(),
    })
}

fn read_family(value: &Value) -> Option<String> {
    match value {
        Value::Array(names) => {
            let names: Option<Vec<&str>> = names.iter().map(Value::as_str).collect();
            Some(names?.join(", "))
        }
        value => value.as_str().map(str::to_owned),
    }
}

/// The variable type for a token type. `None` when Ink has nothing like it.
fn variable_kind(kind: &str) -> Option<VariableKind> {
    Some(match kind {
        "color" => VariableKind::Color,
        "dimension" | "number" | "fontWeight" => VariableKind::Number,
        // Names other tools give the same things.
        "spacing" | "sizing" | "borderRadius" | "borderWidth" | "opacity" | "fontSizes"
        | "fontSize" | "lineHeights" | "lineHeight" | "letterSpacing" | "fontWeights" => {
            VariableKind::Number
        }
        "fontFamily" | "fontFamilies" | "string" | "text" => VariableKind::Text,
        "boolean" => VariableKind::Boolean,
        _ => return None,
    })
}

/// A literal, with whether it is a number without a unit.
fn literal(kind: &str, value: &Value) -> Option<(Term, bool)> {
    Some(match variable_kind(kind)? {
        VariableKind::Color => (Term::Text(read_color(value)?), false),
        VariableKind::Number if kind.starts_with("fontWeight") => {
            (Term::Number(read_weight(value)?), true)
        }
        VariableKind::Number => {
            let (number, bare) = read_number(value)?;
            (Term::Number(number), bare && kind != "dimension")
        }
        VariableKind::Text if kind.starts_with("fontFamil") => {
            (Term::Text(read_family(value)?), false)
        }
        VariableKind::Text => (Term::Text(value.as_str()?.to_owned()), false),
        VariableKind::Boolean => (Term::Boolean(value.as_bool()?), false),
    })
}

/// Guesses the type of a token whose file leaves it out.
fn guess(value: &Value) -> Option<&'static str> {
    if read_color(value).is_some() {
        return Some("color");
    }
    match value {
        Value::Bool(_) => Some("boolean"),
        Value::Number(_) => Some("number"),
        Value::Object(_) => read_number(value).map(|_| "dimension"),
        Value::String(_) => Some(match read_number(value) {
            Some((_, false)) => "dimension",
            Some(_) => "number",
            None => "string",
        }),
        _ => None,
    }
}

/// Reads variables, styles and themes out of a token file.
pub fn import(system: &DesignSystem, text: &str) -> Result<Import, String> {
    if text.len() > LARGEST {
        return Err("The token file is larger than 8 MiB".into());
    }
    let file: Map = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("The token file isn’t valid JSON: {error}"))?;
    let mut tokens = Vec::new();
    collect(&file, "", None, &mut tokens);
    if tokens.is_empty() {
        return Err("The file has no design tokens with a $value".into());
    }
    let mut out = Import {
        themes: system.themes.clone(),
        ..Import::default()
    };
    let own = file.get("$extensions").and_then(|own| own.get(OWN));
    if let Some(themes) = own.and_then(|own| own.get("themes")) {
        let themes: BTreeMap<String, Vec<String>> = serde_json::from_value(themes.clone())
            .map_err(|error| format!("The file’s themes can’t be read: {error}"))?;
        for (axis, values) in themes {
            let known = out.themes.entry(axis).or_default();
            for value in values {
                if !known.contains(&value) {
                    known.push(value);
                }
            }
        }
    }

    let by_path: BTreeMap<&str, &Token> =
        tokens.iter().map(|token| (token.path.as_str(), token)).collect();
    // References lead to the type a token doesn't state.
    let kind_of = |token: &Token| -> Option<String> {
        let mut token = by_path.get(token.path.as_str()).copied()?;
        for _ in 0..=by_path.len() {
            if let Some(kind) = &token.kind {
                return Some(kind.clone());
            }
            match reference(token.value) {
                Some(path) => token = by_path.get(path.as_str()).copied()?,
                None => return guess(token.value).map(str::to_owned),
            }
        }
        None
    };
    let alias = |path: &str, wanted: VariableKind| -> Option<String> {
        if let Some(target) = by_path.get(path) {
            let kind = variable_kind(&kind_of(target)?)?;
            return (kind == wanted).then(|| target.name());
        }
        let name = path.replace('.', "/");
        let known = system.variables.get(&name)?;
        (known.kind == wanted).then_some(name)
    };

    for token in &tokens {
        let name = token.name();
        let Some(kind) = kind_of(token) else {
            out.notes.push(format!("Skipped {name}, which has no type"));
            continue;
        };
        if matches!(kind.as_str(), "typography" | "shadow" | "boxShadow") {
            let title = ["text styles/", "effect styles/"]
                .into_iter()
                .find_map(|group| name.strip_prefix(group))
                .unwrap_or(&name)
                .to_owned();
            let old = system.styles.get(&title);
            match read_style(token, &kind, &by_path, &alias) {
                Ok(mut style) => {
                    if old.is_some_and(|old| old.kind != style.kind) {
                        out.notes
                            .push(format!("Skipped {title}, because it is another kind of style"));
                        continue;
                    }
                    style.origin = old.and_then(|old| old.origin.clone());
                    out.styles.insert(title, style);
                }
                Err(error) => out.notes.push(format!("Skipped {title}: {error}")),
            }
            continue;
        }
        let Some(wanted) = variable_kind(&kind) else {
            out.notes
                .push(format!("Skipped {name}, because Ink has no {kind} variables"));
            continue;
        };
        let old = system.variables.get(&name);
        if old.is_some_and(|old| old.kind != wanted) {
            out.notes
                .push(format!("Skipped {name}, because it has another type here"));
            continue;
        }
        let mut bare = false;
        let mut read = |value: &Value| -> Option<Term> {
            if let Some(path) = reference(value) {
                return alias(&path, wanted).map(Term::alias);
            }
            let (term, unitless) = literal(&kind, value)?;
            bare |= unitless && term != Term::Number(0.);
            Some(term).filter(|term| term.suits(wanted))
        };
        let Some(first) = read(token.value) else {
            out.notes.push(format!("Skipped {name}, whose value Ink cannot read"));
            continue;
        };
        let mut values = vec![ThemedValue {
            value: first,
            theme: Theme::new(),
        }];
        let more = token.own.and_then(|own| own.get("values")?.as_array());
        for entry in more.into_iter().flatten() {
            let theme = entry.get("theme").cloned().unwrap_or_default();
            let theme = serde_json::from_value::<Theme>(theme).ok();
            match theme.zip(entry.get("value").and_then(&mut read)) {
                Some((theme, value)) if !theme.is_empty() => {
                    values.push(ThemedValue { value, theme });
                }
                _ => out.notes.push(format!("Skipped a theme’s value of {name}")),
            }
        }
        for (axis, value) in values.iter().flat_map(|entry| &entry.theme) {
            let known = out.themes.entry(axis.clone()).or_default();
            if !known.contains(value) {
                known.push(value.clone());
            }
        }
        let description = if token.description.is_empty() {
            old.map(|old| old.description.clone()).unwrap_or_default()
        } else {
            token.description.clone()
        };
        let variable = Variable {
            kind: wanted,
            values,
            description,
            unitless: bare,
            origin: old.and_then(|old| old.origin.clone()),
        };
        out.variables.insert(name, variable);
    }

    // An alias to a token that was skipped would leave the rest unusable.
    loop {
        let known = |name: &str| {
            out.variables.contains_key(name) || system.variables.contains_key(name)
        };
        let broken = out
            .variables
            .iter()
            .find(|(_, variable)| variable.aliases().any(|target| !known(target)))
            .map(|(name, _)| name.clone());
        let Some(name) = broken else { break };
        out.variables.remove(&name);
        out.notes
            .push(format!("Skipped {name}, which refers to nothing here"));
    }
    let known: BTreeSet<&String> = out.variables.keys().chain(system.variables.keys()).collect();
    for style in out.styles.values_mut() {
        style.bindings.retain(|_, name| known.contains(name));
    }
    let mut merged = system.clone();
    merged.themes.clone_from(&out.themes);
    merged.variables.extend(out.variables.clone());
    merged.styles.extend(out.styles.clone());
    merged.validate()?;
    out.notes.truncate(50);
    Ok(out)
}

fn read_style(
    token: &Token,
    kind: &str,
    by_path: &BTreeMap<&str, &Token>,
    alias: &dyn Fn(&str, VariableKind) -> Option<String>,
) -> Result<Style, String> {
    let mut value = token.value;
    let mut own = token.own;
    for _ in 0..by_path.len() {
        let Some(path) = reference(value) else { break };
        let target = by_path
            .get(path.as_str())
            .ok_or_else(|| format!("{path} is not in the file"))?;
        (value, own) = (target.value, target.own);
    }
    let mut style = Style {
        description: token.description.clone(),
        ..Style::default()
    };
    // A part that refers to a token keeps that link. The value it has now is only a fallback.
    let resolve = |value: &'_ Value| -> Option<Value> {
        let mut value = value.clone();
        for _ in 0..=by_path.len() {
            match reference(&value) {
                Some(path) => value = by_path.get(path.as_str())?.value.clone(),
                None => return Some(value),
            }
        }
        None
    };
    if kind == "typography" {
        let parts = value.as_object().ok_or("its value is not a set of properties")?;
        let mut look = TextLook::default();
        let mut bind = |key: &str, path: &str, wanted: VariableKind| -> Option<Value> {
            let part = parts.get(key)?;
            if let Some(name) = reference(part).and_then(|to| alias(&to, wanted)) {
                style.bindings.insert(path.into(), name);
            }
            resolve(part)
        };
        let number = VariableKind::Number;
        if let Some(family) = bind("fontFamily", "font_family", VariableKind::Text) {
            look.font_family = read_family(&family).ok_or("its font can’t be read")?;
        }
        if let Some((size, _)) = bind("fontSize", "font_size", number).and_then(|v| read_number(&v)) {
            look.font_size = size;
        }
        if let Some(weight) = bind("fontWeight", "font_weight", number).and_then(|v| read_weight(&v)) {
            look.font_weight = weight.round().clamp(1., 1000.) as u16;
        }
        let height = bind("lineHeight", "typography.line_height", number);
        if let Some((height, bare)) = height.and_then(|v| read_number(&v)) {
            look.line_height = Some(if bare { height } else { height / look.font_size });
            if !bare {
                // Ink measures lines in font sizes, so a length can't stay linked.
                style.bindings.remove("typography.line_height");
            }
        }
        let mut bind = |key: &str, path: &str| -> Option<Value> {
            let part = parts.get(key)?;
            if let Some(name) = reference(part).and_then(|to| alias(&to, number)) {
                style.bindings.insert(path.into(), name);
            }
            resolve(part)
        };
        let spacing = bind("letterSpacing", "typography.letter_spacing");
        if let Some((spacing, _)) = spacing.and_then(|v| read_number(&v)) {
            look.letter_spacing = spacing;
        }
        for (key, on) in [
            ("italic", &mut look.italic),
            ("underline", &mut look.underline),
            ("strikethrough", &mut look.strikethrough),
        ] {
            let part = own.and_then(|own| own.get(key));
            *on = part.and_then(Value::as_bool).unwrap_or(false);
            let link = part.and_then(reference);
            if let Some(name) = link.and_then(|to| alias(&to, VariableKind::Boolean)) {
                style.bindings.insert(format!("typography.{key}"), name);
            }
        }
        style.text = Some(look);
        return Ok(style);
    }
    style.kind = StyleKind::Effects;
    if let Some(effects) = own.and_then(|own| own.get("effects")) {
        style.effects = serde_json::from_value(effects.clone()).map_err(|e| e.to_string())?;
        let bindings = own.and_then(|own| own.get("bindings")).cloned();
        style.bindings = serde_json::from_value(bindings.unwrap_or_else(|| json!({})))
            .map_err(|e| e.to_string())?;
        return Ok(style);
    }
    let shadows: Vec<&Value> = match value {
        Value::Array(shadows) => shadows.iter().rev().collect(),
        one => vec![one],
    };
    for (index, parts) in shadows.into_iter().enumerate() {
        let mut shadow = ShadowEffect::default();
        let mut bind = |key: &str, part: &str, wanted: VariableKind| -> Option<Value> {
            let value = parts.get(key)?;
            if let Some(name) = reference(value).and_then(|to| alias(&to, wanted)) {
                style.bindings.insert(format!("{index}.{part}"), name);
            }
            resolve(value)
        };
        let color = bind("color", "color", VariableKind::Color).and_then(|v| read_color(&v));
        shadow.color = color.ok_or("a shadow has no color Ink can read")?;
        for (keys, part, slot) in [
            (["offsetX", "x"], "x", &mut shadow.x),
            (["offsetY", "y"], "y", &mut shadow.y),
            (["blur", "blur"], "blur", &mut shadow.blur),
            (["spread", "spread"], "spread", &mut shadow.spread),
        ] {
            let found = keys
                .into_iter()
                .find_map(|key| bind(key, part, VariableKind::Number));
            *slot = found.and_then(|v| read_number(&v)).map_or(0., |(n, _)| n);
        }
        let inset = parts.get("inset").and_then(Value::as_bool) == Some(true)
            || parts.get("type").and_then(Value::as_str) == Some("innerShadow");
        style.effects.push(Effect {
            visible: true,
            kind: if inset {
                EffectKind::InnerShadow(shadow)
            } else {
                EffectKind::DropShadow(shadow)
            },
        });
    }
    Ok(style)
}
