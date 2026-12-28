//! Says why a program was refused, from where the reader stopped.

use super::{
    Kind, MAX_CALLS, MAX_DEPTH, MAX_NESTING, MAX_READS, MAX_TURNS, MAX_VARS, Parser, Reg, Type,
};
use crate::shader::{graph::MAX_OPS, lex};

const UNSUPPORTED: [&str; 14] = [
    "while",
    "do",
    "switch",
    "struct",
    "discard",
    "layout",
    "varying",
    "attribute",
    "uint",
    "bvec2",
    "bvec3",
    "bvec4",
    "mat3",
    "mat4",
];

/// Why a program cannot run, in words for the person or agent who wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub message: String,
    /// Counted from 1. Missing when the whole program is at fault.
    pub line: Option<usize>,
}

impl Fault {
    pub fn whole(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            line: None,
        }
    }

    /// `at` is a part of `code`.
    fn at(code: &str, at: &str, message: impl Into<String>) -> Self {
        let offset = (at.as_ptr() as usize).checked_sub(code.as_ptr() as usize);
        let before = offset.and_then(|offset| code.as_bytes().get(..offset));
        Self {
            message: message.into(),
            line: before.map(|text| 1 + text.iter().filter(|b| **b == b'\n').count()),
        }
    }
}

/// Explains source that could not be split into tokens. `at` is what was left of it.
pub(super) fn unread(code: &str, mut at: &str) -> Fault {
    if code.len() > lex::MAX_SOURCE {
        let most = lex::MAX_SOURCE / 1024;
        return Fault::whole(format!("The source is longer than {most} KiB"));
    }
    loop {
        at = at.trim_ascii_start();
        if at.starts_with("//") {
            at = lex::line(at).1;
        } else if let Some(comment) = at.strip_prefix("/*") {
            let Some((_, rest)) = comment.split_once("*/") else {
                return Fault::at(code, at, "This comment has no “*/”");
            };
            at = rest;
        } else {
            break;
        }
    }
    let Some(first) = at.chars().next() else {
        return Fault::whole("An #ifdef or #ifndef has no #endif");
    };
    if first == '#' {
        let name = lex::lex(lex::line(&at[1..]).0).map_or("", |(name, _)| name);
        let message = match name {
            "if" | "elif" => format!("“#{name}” isn’t supported. Use #ifdef or #ifndef"),
            "else" | "endif" => format!("“#{name}” has no #ifdef"),
            "define" => "This #define can’t be used. Write a helper function instead of a macro with arguments".into(),
            _ => format!("“#{name}” isn’t supported"),
        };
        return Fault::at(code, at, message);
    }
    let message = match lex::lex(at) {
        None => format!("“{first}” isn’t allowed in GLSL"),
        Some(_) => format!(
            "The program has more than {} words and symbols, counting macros",
            lex::MAX_TOKENS
        ),
    };
    Fault::at(code, at, message)
}

pub(super) fn label(ty: Type) -> String {
    match (ty.kind, ty.width) {
        (Kind::Mat, _) => "mat2".into(),
        (Kind::Bool, _) => "bool".into(),
        (Kind::Float, 1) => "float".into(),
        (Kind::Int, 1) => "int".into(),
        (Kind::Float, width) => format!("vec{width}"),
        (Kind::Int, width) => format!("ivec{width}"),
    }
}

impl Parser<'_> {
    /// Notes the reason and refuses the program. Only for problems that nothing recovers from.
    pub(super) fn refuse<T>(&mut self, why: impl Into<String>) -> Option<T> {
        self.problem.get_or_insert_with(|| why.into());
        None
    }

    pub(super) fn refuse_call<T>(&mut self, name: &str, args: &[Reg]) -> Option<T> {
        let args: Vec<_> = args.iter().map(|arg| label(arg.ty)).collect();
        self.refuse(format!(
            "“{name}({})” isn’t available. Check the arguments or define the function first",
            args.join(", ")
        ))
    }

    pub(super) fn refuse_pair<T>(&mut self, op: &str, a: Reg, b: Reg) -> Option<T> {
        let [a, b] = [a.ty, b.ty].map(label);
        self.refuse(format!("“{op}” can’t combine {a} and {b}"))
    }

    pub(super) fn refuse_calls<T>(&mut self) -> Option<T> {
        self.refuse(format!(
            "Functions call each other more than {MAX_CALLS} levels deep"
        ))
    }

    pub(super) fn refuse_loop<T>(&mut self) -> Option<T> {
        self.refuse(format!(
            "A loop needs a fixed limit of at most {MAX_TURNS} turns"
        ))
    }

    pub(super) fn refuse_sampler<T>(&mut self, name: &str) -> Option<T> {
        self.refuse(format!(
            "“{name}” isn’t an image Ink supplies. Use uLayer, uBackdrop or iChannel0 to iChannel3"
        ))
    }

    pub(super) fn refuse_target<T>(&mut self, name: &str) -> Option<T> {
        self.refuse(if UNSUPPORTED.contains(&name) {
            format!("“{name}” isn’t supported")
        } else {
            format!("“{name}” isn’t a variable that can change")
        })
    }

    pub(super) fn refuse_setting<T>(&mut self, name: &str) -> Option<T> {
        let given = self.uniforms.is_some_and(|v| v.get(name).is_some())
            || self.defaults.contains_key(name);
        self.refuse(if given {
            format!("The value of “{name}” doesn’t fit its type")
        } else if self.declared.contains_key(name) {
            format!("“{name}” has no value. Give the uniform a value or a @default")
        } else {
            format!("“{name}” isn’t defined")
        })
    }

    pub(super) fn fault(&self, code: &str) -> Fault {
        let last = self.last;
        let message = if self.reads > MAX_READS {
            "Loops and calls repeat too much code. Use fewer turns".into()
        } else if self.graph.is_full() {
            format!(
                "The program needs more than {MAX_OPS} steps for each pixel. Use fewer loop turns or layers of noise"
            )
        } else if self.nesting > MAX_NESTING {
            format!("Blocks are nested more than {MAX_NESTING} levels deep")
        } else if self.depth > MAX_DEPTH {
            format!("An expression is nested more than {MAX_DEPTH} levels deep")
        } else if self.vars.len() >= MAX_VARS {
            format!("More than {MAX_VARS} variables are in use at once")
        } else if let Some(problem) = &self.problem {
            problem.clone()
        } else if let Some(wanted) = self.wanted {
            match self.peek() {
                Some("[") => "Arrays aren’t supported".into(),
                Some(next) => format!("Expected “{wanted}” before “{next}”"),
                None => format!("Expected “{wanted}” at the end"),
            }
        } else if self.peek().is_none()
            && !["main", "mainImage"]
                .iter()
                .any(|name| self.functions.contains_key(name))
        {
            return Fault::whole(
                "The program needs void main() or void mainImage(out vec4 color, in vec2 point)",
            );
        } else if UNSUPPORTED.contains(&last) {
            format!("“{last}” isn’t supported")
        } else {
            format!("“{last}” can’t be used here")
        };
        Fault::at(code, last, message)
    }
}
