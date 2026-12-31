//! Settings of a layer in a prototype, apart from what it does: `design.prototype`.

use super::poses::{check_changes, check_recordings, check_states};
use super::reactions::check_reactions;
use super::*;

/// A value someone changes while they use a prototype.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    Flag(bool),
    Number(f64),
    Text(String),
}

impl Scalar {
    /// How it reads on a text layer.
    pub fn shown(&self) -> String {
        match self {
            Self::Flag(flag) => flag.to_string(),
            Self::Number(number) => number.to_string(),
            Self::Text(text) => text.clone(),
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Text(text) if text.is_empty())
    }

    /// A text that holds a number counts as one, because people type them.
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Text(text) => text.trim().parse().ok().filter(|n: &f64| n.is_finite()),
            Self::Flag(_) => None,
        }
    }

    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Flag(a), Self::Flag(b)) => a == b,
            (Self::Text(a), Self::Text(b)) => a == b,
            _ => self.number().is_some() && self.number() == other.number(),
        }
    }
}

/// What a value is compared with or set to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Operand {
    Scalar(Scalar),
    Other(Named),
}

/// Another value, by name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    Equal,
    NotEqual,
    More,
    Less,
    AtLeast,
    AtMost,
    Contains,
    Empty,
    Filled,
}

impl Comparison {
    /// Whether it compares with something.
    pub fn is_binary(self) -> bool {
        !matches!(self, Self::Empty | Self::Filled)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    /// The name of the value to look at.
    pub value: String,
    pub is: Comparison,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub than: Option<Operand>,
    /// Compares how many characters it has.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub length: bool,
}

impl Test {
    /// `read` looks a value up by name. One that is missing passes no test.
    pub fn passes(&self, read: &impl Fn(&str) -> Option<Scalar>) -> bool {
        let Some(own) = read(&self.value) else {
            return false;
        };
        let own = if self.length {
            Scalar::Number(own.shown().chars().count() as f64)
        } else {
            own
        };
        let than = match &self.than {
            Some(Operand::Scalar(than)) => Some(than.clone()),
            Some(Operand::Other(other)) => read(&other.value),
            None => None,
        };
        match self.is {
            Comparison::Empty => own.is_empty(),
            Comparison::Filled => !own.is_empty(),
            is => than.is_some_and(|than| {
                let order = || own.number()?.partial_cmp(&than.number()?);
                match is {
                    Comparison::Equal => own.matches(&than),
                    Comparison::NotEqual => !own.matches(&than),
                    Comparison::More => order().is_some_and(std::cmp::Ordering::is_gt),
                    Comparison::Less => order().is_some_and(std::cmp::Ordering::is_lt),
                    Comparison::AtLeast => order().is_some_and(std::cmp::Ordering::is_ge),
                    Comparison::AtMost => order().is_some_and(std::cmp::Ordering::is_le),
                    _ => own
                        .shown()
                        .to_lowercase()
                        .contains(&than.shown().to_lowercase()),
                }
            }),
        }
    }
}

/// Tests that all have to pass, or one of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tests {
    pub tests: Vec<Test>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
}

impl Tests {
    pub fn pass(&self, read: &impl Fn(&str) -> Option<Scalar>) -> bool {
        let mut tests = self.tests.iter();
        if self.any {
            tests.any(|test| test.passes(read))
        } else {
            tests.all(|test| test.passes(read))
        }
    }
}

/// Which variant an instance shows, going by values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tie {
    pub tests: Vec<Test>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
    /// The variant property that follows, and its value when the tests pass or don't.
    pub property: String,
    pub on: String,
    pub off: String,
}

impl Tie {
    pub fn pass(&self, read: &impl Fn(&str) -> Option<Scalar>) -> bool {
        let mut tests = self.tests.iter();
        if self.any {
            tests.any(|test| test.passes(read))
        } else {
            tests.all(|test| test.passes(read))
        }
    }

    /// The value to set when someone switches the instance by hand, if there is just one answer.
    pub fn answer(&self, on: bool) -> Option<(&str, Scalar)> {
        let [test] = self.tests.as_slice() else {
            return None;
        };
        let Some(Operand::Scalar(than)) = &test.than else {
            return None;
        };
        if test.is != Comparison::Equal || test.length {
            return None;
        }
        let be = match (on, than) {
            (true, than) => than.clone(),
            (false, Scalar::Flag(flag)) => Scalar::Flag(!flag),
            // Another choice takes over instead.
            (false, _) => return None,
        };
        Some((&test.value, be))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scroll {
    Vertical,
    Horizontal,
    Both,
}

impl Scroll {
    pub fn axes(self) -> [bool; 2] {
        [self != Self::Vertical, self != Self::Horizontal]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pin {
    /// Stays where it is while the rest scrolls.
    Fixed,
    /// Scrolls until it reaches the edge.
    Sticky,
}

/// The settings this version knows.
pub const SETTINGS: &[&str] = &[
    "start",
    "scroll",
    "fold",
    "pin",
    "values",
    "input",
    "shows",
    "tie",
    "visible",
    "states",
    "pair",
    "tests",
    "reactions",
    "drag",
];

impl NodeDesign {
    pub(super) fn setting<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        serde_json::from_value(self.prototype.get(name)?.clone()).ok()
    }

    pub fn start(&self) -> Option<Start> {
        self.setting("start")
    }

    pub fn scroll(&self) -> Option<Scroll> {
        self.setting("scroll")
    }

    /// The authored viewport height of a vertically scrolling screen, in design units.
    pub fn fold(&self) -> Option<f32> {
        self.setting::<f32>("fold")
            .filter(|h| h.is_finite() && *h >= 1.)
    }

    pub fn pin(&self) -> Option<Pin> {
        self.setting("pin")
    }

    /// Values that belong to this layer, with what they are at first.
    pub fn values(&self) -> BTreeMap<String, Scalar> {
        self.setting("values").unwrap_or_default()
    }

    /// The value that typing into the layer changes.
    pub fn input(&self) -> Option<Named> {
        self.setting("input")
    }

    /// The value that the text shows, with typing or without.
    pub fn text_value(&self) -> Option<Named> {
        self.input().or_else(|| self.setting("shows"))
    }

    pub fn tie(&self) -> Option<Tie> {
        self.setting("tie")
    }

    /// When the layer shows.
    pub fn shows_when(&self) -> Option<Tests> {
        self.setting("visible")
    }

    /// Whether a prototype can show the layer in another way than it is drawn.
    pub fn is_live(&self) -> bool {
        let live = [
            "scroll",
            "pin",
            "input",
            "shows",
            "tie",
            "visible",
            "states",
            "reactions",
            "drag",
        ];
        live.iter().any(|name| self.prototype.contains_key(*name))
    }
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, String> {
    serde_json::from_value(value.clone()).map_err(|e| e.to_string())
}

/// Whether something can name a value.
pub(super) fn check_name(name: &str) -> Result<(), String> {
    let count = name.chars().count();
    if (1..=80).contains(&count) && name.trim() == name {
        Ok(())
    } else {
        Err("a value needs a name of 1 to 80 characters".into())
    }
}

fn check_operand(operand: &Operand) -> Result<(), String> {
    match operand {
        Operand::Scalar(Scalar::Text(text)) if text.len() > 10_000 => {
            Err("a value can have at most 10000 characters".into())
        }
        Operand::Scalar(_) => Ok(()),
        Operand::Other(other) => check_name(&other.value),
    }
}

pub(super) fn check_tests(tests: &[Test]) -> Result<(), String> {
    if tests.is_empty() || tests.len() > 20 {
        return Err("it needs 1 to 20 tests".into());
    }
    for test in tests {
        check_name(&test.value)?;
        match (&test.than, test.is.is_binary()) {
            (None, true) => return Err("this comparison needs than".into()),
            (Some(_), false) => return Err("empty and filled don't take than".into()),
            (Some(than), _) => check_operand(than)?,
            (None, false) => {}
        }
    }
    Ok(())
}

pub(super) fn check_set(set: &Set) -> Result<(), String> {
    check_name(&set.value)?;
    let ways = [set.be.is_some(), set.add.is_some(), set.flip];
    if ways.into_iter().filter(|way| *way).count() != 1 {
        return Err("set needs one of be, add and flip".into());
    }
    set.be.as_ref().map_or(Ok(()), check_operand)
}

/// Checks a setting the way an author writes it.
pub(super) fn check_setting(name: &str, value: &Value) -> Result<(), String> {
    let checked = match name {
        "start" => read::<Start>(value).and_then(|start| check_name(&start.name)),
        "scroll" => read::<Scroll>(value).map(drop),
        "fold" => read::<f32>(value).and_then(|height| {
            if height.is_finite() && height >= 1. {
                Ok(())
            } else {
                Err("the fold must be at least one unit below the top".into())
            }
        }),
        "pin" => read::<Pin>(value).map(drop),
        "values" => read::<BTreeMap<String, Scalar>>(value).and_then(|values| {
            values.iter().try_for_each(|(name, first)| {
                check_name(name)?;
                check_operand(&Operand::Scalar(first.clone()))
            })
        }),
        "input" | "shows" => read::<Named>(value).and_then(|input| check_name(&input.value)),
        "tie" => read::<Tie>(value).and_then(|tie| check_tests(&tie.tests)),
        "states" => read::<BTreeMap<String, State>>(value).and_then(|all| check_states(&all)),
        "pair" => read::<String>(value).and_then(|pair| check_name(&pair)),
        "tests" => {
            read::<BTreeMap<String, Recording>>(value).and_then(|all| check_recordings(&all))
        }
        name if name.starts_with(IN) => check_changes(value),
        "reactions" => check_reactions(value),
        "drag" => read::<Dragging>(value).and_then(|drag| drag.check()),
        "visible" => read::<Tests>(value).and_then(|tests| check_tests(&tests.tests)),
        _ => {
            return Err(format!(
                "There is no prototype setting {name}. Use {}. Links are design.interactions",
                SETTINGS.join(", ")
            ));
        }
    };
    checked.map_err(|reason| format!("The prototype setting {name} is invalid: {reason}"))
}

/// A place where someone can start to play.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beginning {
    pub id: String,
    pub name: String,
}

impl Document {
    /// Frames that were named as a starting point, page by page. An instance never takes this from
    /// its component.
    pub fn beginnings(&self) -> Vec<Beginning> {
        let pages = self.pages.iter();
        let ids = pages.flat_map(|page| {
            let roots = self.roots.iter();
            roots.filter(move |id| self.nodes.get(*id).is_some_and(|n| n.page_id == page.id))
        });
        let named = ids.filter(|id| self.is_screen(id)).filter_map(|id| {
            let name = self.nodes.get(id)?.design.start()?.name;
            Some(Beginning {
                id: id.clone(),
                name,
            })
        });
        named.collect()
    }
}
