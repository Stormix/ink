//! Switches for the skills that come with Ink. They apply to chat. An agent connected from outside
//! has them all.

use super::*;
use ink_script::SKILLS;

fn set(name: &str, on: bool) {
    change(|p| {
        p.skills_off.retain(|other| other != name);
        if !on {
            p.skills_off.push(name.to_owned());
        }
    });
}

pub(super) fn rows() -> impl Iterator<Item = Row> {
    let prefs = prefs();
    SKILLS.iter().map(move |skill| {
        let on = !prefs.skills_off.iter().any(|name| name == skill.name);
        found(skill.name, "skills built-in guides chat", |title| {
            toggle(
                title,
                skill.description,
                on,
                move |_, on| set(skill.name, on),
                None,
            )
        })
    })
}
