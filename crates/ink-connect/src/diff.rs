//! The lines a write changes, for showing before it happens.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A line near the change. Values on it are hidden: see `mask`.
    Context,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// The line's number in the new file, or in the old one for a removed line.
    pub number: usize,
    pub text: String,
}

const CONTEXT: usize = 2;
const WIDTH: usize = 400;
/// Above this many pairs of lines, the changed part is shown as all removed, then all added.
const PAIRS: usize = 250_000;

/// What turns `before` into `after`, with two lines around it.
pub fn lines(before: &str, after: &str) -> Vec<Line> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - head;
    let tail = (0..room)
        .take_while(|i| old[old.len() - 1 - i] == new[new.len() - 1 - i])
        .count();
    let (gone, come) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut out = Vec::new();
    if gone.is_empty() && come.is_empty() {
        return out;
    }
    let context = |range: std::ops::Range<usize>, out: &mut Vec<Line>| {
        out.extend(range.map(|index| Line {
            kind: Kind::Context,
            number: index + 1,
            text: mask(new[index]),
        }))
    };
    context(head.saturating_sub(CONTEXT)..head, &mut out);
    if let ([gone], [come]) = (gone, come)
        && gone.len().max(come.len()) > WIDTH
    {
        // One long line, as a file without line breaks is: show only what differs in it.
        let (gone, come) = within(gone, come);
        out.push(line(Kind::Removed, head, &gone));
        out.push(line(Kind::Added, head, &come));
    } else {
        for (kind, index, text) in pair(gone, come) {
            out.push(match kind {
                Kind::Context => line(kind, head + index, &mask(text)),
                _ => line(kind, head + index, text),
            });
        }
    }
    let rest = new.len() - tail;
    context(rest..(rest + CONTEXT).min(new.len()), &mut out);
    out
}

fn line(kind: Kind, index: usize, text: &str) -> Line {
    let mut text = text.to_owned();
    if let Some((at, _)) = text.char_indices().nth(WIDTH) {
        text.truncate(at);
        text.push('…');
    }
    Line {
        kind,
        number: index + 1,
        text,
    }
}

/// The part of each line that the other does not have, marked where text was left out.
fn within(gone: &str, come: &str) -> (String, String) {
    let head = gone
        .char_indices()
        .zip(come.chars())
        .find(|((_, a), b)| a != b)
        .map_or(gone.len().min(come.len()), |((at, _), _)| at);
    let tail = gone[head..]
        .chars()
        .rev()
        .zip(come[head..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let part = |text: &str| format!("…{}…", &text[head..text.len() - tail]);
    (part(gone), part(come))
}

/// Removed and added lines in reading order, keeping lines both sides share in between.
fn pair<'a>(gone: &[&'a str], come: &[&'a str]) -> Vec<(Kind, usize, &'a str)> {
    let mut out = Vec::new();
    if gone.len().saturating_mul(come.len()) > PAIRS {
        out.extend(gone.iter().enumerate().map(|(i, t)| (Kind::Removed, i, *t)));
        out.extend(come.iter().enumerate().map(|(i, t)| (Kind::Added, i, *t)));
        return out;
    }
    let width = come.len() + 1;
    let mut common = vec![0u32; (gone.len() + 1) * width];
    for i in (0..gone.len()).rev() {
        for j in (0..come.len()).rev() {
            common[i * width + j] = if gone[i] == come[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < gone.len() || j < come.len() {
        if i < gone.len() && j < come.len() && gone[i] == come[j] {
            out.push((Kind::Context, j, come[j]));
            (i, j) = (i + 1, j + 1);
        } else if j == come.len()
            || (i < gone.len() && common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            out.push((Kind::Removed, i, gone[i]));
            i += 1;
        } else {
            out.push((Kind::Added, j, come[j]));
            j += 1;
        }
    }
    out
}

/// A line outside the change with its value left out, because another server's entry can hold a
/// token. Names, brackets and table headers stay, so the place is still recognisable.
fn mask(line: &str) -> String {
    let body = line.trim();
    let shape = |text: &str| {
        text.chars()
            .all(|c| "{}[],".contains(c) || c.is_whitespace())
    };
    if shape(body) || (body.starts_with('[') && body.ends_with(']') && !body.contains('"')) {
        return line.to_owned();
    }
    let split = if body.starts_with('"') {
        body[1..].find('"').and_then(|end| {
            let rest = &body[end + 2..];
            rest.trim_start()
                .starts_with(':')
                .then(|| line.len() - rest.trim_start().len() + 1)
        })
    } else {
        body.find('=').map(|at| line.len() - body.len() + at + 1)
    };
    match split {
        Some(at) if shape(&line[at..]) => line.to_owned(),
        Some(at) => format!("{} …", &line[..at]),
        None => format!("{}…", &line[..line.len() - line.trim_start().len()]),
    }
}
