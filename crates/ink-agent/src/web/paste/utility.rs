//! Local defaults for Paste HTML. Keep docs/paste-html-utilities.md in sync.

use std::collections::BTreeSet;
use std::fmt::Write;

use super::super::grid;

pub fn defaults(classes: &BTreeSet<String>, unsupported: &mut Vec<String>) -> String {
    let mut css = String::new();
    for class in classes {
        let Some(style) = declaration(class) else {
            super::note(unsupported, class);
            continue;
        };
        // Zero specificity lets even a supplied type selector override the defaults.
        let _ = writeln!(css, r#":where([class~="{class}"]){{{style}}}"#);
    }
    css
}

fn declaration(class: &str) -> Option<String> {
    if let Some(value) = class
        .strip_prefix("grid-cols-[")
        .and_then(|s| s.strip_suffix(']'))
    {
        if !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.(),-%/".contains(&c))
        {
            return None;
        }
        let value = value.replace('_', " ");
        grid::parse(&value, 1., 0.)?;
        return Some(format!("grid-template-columns:{value}"));
    }
    if !class
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"-[]#.%/".contains(&c))
    {
        return None;
    }
    let style = match class {
        "block" | "inline" | "inline-block" | "flex" | "inline-flex" | "grid" | "inline-grid" => {
            return Some(format!("display:{class}"));
        }
        "hidden" => "display:none",
        "col-span-full" => "grid-column:1 / -1",
        "justify-items-start" => "justify-items:start",
        "justify-items-center" => "justify-items:center",
        "justify-items-end" => "justify-items:end",
        "justify-self-stretch" => "justify-self:stretch",
        "self-stretch" => "align-self:stretch",
        "content-start" => "align-content:start",
        "flex-row" => "flex-direction:row",
        "flex-col" => "flex-direction:column",
        "flex-row-reverse" => "flex-direction:row-reverse",
        "flex-col-reverse" => "flex-direction:column-reverse",
        "flex-wrap" => "flex-wrap:wrap",
        "flex-nowrap" => "flex-wrap:nowrap",
        "flex-1" => "flex:1 1 0%",
        "flex-auto" => "flex:1 1 auto",
        "flex-none" => "flex:none",
        "grow" => "flex-grow:1",
        "grow-0" => "flex-grow:0",
        "shrink" => "flex-shrink:1",
        "shrink-0" => "flex-shrink:0",
        "items-start" => "align-items:flex-start",
        "items-center" => "align-items:center",
        "items-end" => "align-items:flex-end",
        "items-stretch" => "align-items:stretch",
        "items-baseline" => "align-items:baseline",
        "justify-start" => "justify-content:flex-start",
        "justify-center" => "justify-content:center",
        "justify-end" => "justify-content:flex-end",
        "justify-between" => "justify-content:space-between",
        "justify-around" => "justify-content:space-around",
        "justify-evenly" => "justify-content:space-evenly",
        "place-items-center" => "place-items:center",
        "text-xs" => "font-size:12px;line-height:16px",
        "text-sm" => "font-size:14px;line-height:20px",
        "text-base" => "font-size:16px;line-height:24px",
        "text-lg" => "font-size:18px;line-height:28px",
        "text-xl" => "font-size:20px;line-height:28px",
        "text-2xl" => "font-size:24px;line-height:32px",
        "text-3xl" => "font-size:30px;line-height:36px",
        "text-4xl" => "font-size:36px;line-height:40px",
        "text-left" => "text-align:left",
        "text-center" => "text-align:center",
        "text-right" => "text-align:right",
        "text-justify" => "text-align:justify",
        "font-light" => "font-weight:300",
        "font-normal" => "font-weight:400",
        "font-medium" => "font-weight:500",
        "font-semibold" => "font-weight:600",
        "font-bold" => "font-weight:700",
        "font-extrabold" => "font-weight:800",
        "italic" => "font-style:italic",
        "underline" => "text-decoration-line:underline",
        "rounded-none" => "border-radius:0",
        "rounded-sm" => "border-radius:2px",
        "rounded" => "border-radius:4px",
        "rounded-md" => "border-radius:6px",
        "rounded-lg" => "border-radius:8px",
        "rounded-xl" => "border-radius:12px",
        "rounded-2xl" => "border-radius:16px",
        "rounded-3xl" => "border-radius:24px",
        "rounded-full" => "border-radius:9999px",
        _ => return parameterized(class),
    };
    Some(style.into())
}

fn parameterized(class: &str) -> Option<String> {
    for (prefix, property) in [("col-span-", "grid-column"), ("row-span-", "grid-row")] {
        if let Some(span) = class.strip_prefix(prefix) {
            let n = span
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=ink_model::MAX_TRACKS).contains(n))?;
            return Some(format!("{property}:span {n} / span {n}"));
        }
    }
    if let Some(count) = class.strip_prefix("grid-cols-") {
        let n = count
            .parse::<u16>()
            .ok()
            .filter(|n| (1..=ink_model::MAX_TRACKS).contains(n))?;
        return Some(format!("grid-template-columns:repeat({n},minmax(0,1fr))"));
    }
    if let Some(name) = class.strip_prefix("bg-") {
        return Some(format!("background-color:{}", color(name)?));
    }
    if let Some(name) = class.strip_prefix("text-") {
        return Some(match color(name) {
            Some(c) => format!("color:{c}"),
            None => format!("font-size:{}", length(name)?),
        });
    }
    if let Some(value) = class.strip_prefix("rounded-") {
        return Some(format!("border-radius:{}", length(value)?));
    }
    let (prefix, value) = class.rsplit_once('-')?;
    let property = match prefix {
        "p" => "padding",
        "px" => "padding-inline",
        "py" => "padding-block",
        "pt" => "padding-top",
        "pr" => "padding-right",
        "pb" => "padding-bottom",
        "pl" => "padding-left",
        "m" => "margin",
        "mx" => "margin-inline",
        "my" => "margin-block",
        "mt" => "margin-top",
        "mr" => "margin-right",
        "mb" => "margin-bottom",
        "ml" => "margin-left",
        "gap" => "gap",
        "gap-x" => "column-gap",
        "gap-y" => "row-gap",
        "w" => "width",
        "h" => "height",
        "min-w" => "min-width",
        "min-h" => "min-height",
        "max-w" => "max-width",
        "max-h" => "max-height",
        _ => return None,
    };
    let size = property.ends_with("width") || property.ends_with("height");
    let value = match value {
        "auto" if property.starts_with("margin") || matches!(prefix, "w" | "h") => "auto".into(),
        "full" if size => "100%".into(),
        "screen" if size && prefix.ends_with('w') => "100vw".into(),
        "screen" if size => "100vh".into(),
        "1/2" if size => "50%".into(),
        "1/3" if size => "33.333333%".into(),
        "2/3" if size => "66.666667%".into(),
        "1/4" if size => "25%".into(),
        "3/4" if size => "75%".into(),
        "px" => "1px".into(),
        s if s.starts_with('[') => length(s)?.into(),
        s => format!("{}px", number(s, 256.)? * 4.),
    };
    Some(format!("{property}:{value}"))
}

fn number(s: &str, max: f64) -> Option<f64> {
    if s.ends_with('.') || !s.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return None;
    }
    s.parse().ok().filter(|n| *n <= max)
}

fn length(s: &str) -> Option<&str> {
    let value = s.strip_prefix('[')?.strip_suffix(']')?;
    let (n, unit) = value.split_at(value.find(|c: char| c != '.' && !c.is_ascii_digit())?);
    let max = match unit {
        "px" => 4096.,
        "em" | "rem" => 128.,
        "%" | "vw" | "vh" => 100.,
        _ => return None,
    };
    number(n, max)?;
    Some(value)
}

fn color(name: &str) -> Option<&str> {
    Some(match name {
        "white" => "#fff",
        "black" => "#000",
        "transparent" => "transparent",
        "slate-50" => "#f8fafc",
        "slate-100" => "#f1f5f9",
        "slate-500" => "#64748b",
        "slate-700" => "#334155",
        "slate-900" => "#0f172a",
        "gray-50" => "#f9fafb",
        "gray-100" => "#f3f4f6",
        "gray-200" => "#e5e7eb",
        "gray-500" => "#6b7280",
        "gray-700" => "#374151",
        "gray-900" => "#111827",
        "red-500" => "#ef4444",
        "green-500" => "#22c55e",
        "blue-500" => "#3b82f6",
        "blue-600" => "#2563eb",
        "indigo-600" => "#4f46e5",
        _ => {
            let value = name.strip_prefix('[')?.strip_suffix(']')?;
            let hex = value.strip_prefix('#')?;
            if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            value
        }
    })
}
