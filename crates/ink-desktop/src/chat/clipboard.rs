//! Whether a paste into a message is an image or text, when the clipboard has both, and what an
//! attached image is called.

/// `names` are the names and paths of the files on the clipboard.
///
/// Word processors and spreadsheets add a picture of the copied text, and then the text matters.
/// Browsers put an address beside a copied image, and file managers the names of the files.
pub fn is_image(text: &str, html: Option<&str>, names: &[String]) -> bool {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    lines.all(|line| names.iter().any(|name| name == line)) || html.is_some_and(is_lone)
}

/// The most characters of a file name shown in a message.
const LONGEST: usize = 32;

/// What a message calls an image. The text and the agent use the same name, so no two are alike.
pub fn name(file: Option<&str>, taken: &[&str]) -> String {
    let free = |name: &String| !taken.contains(&name.as_str());
    let words = file
        .unwrap_or_default()
        .split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return (1..).map(|n| format!("Image {n}")).find(free).unwrap();
    }
    let name = shorten(&words.join(" "));
    if free(&name) {
        return name;
    }
    let dot = name.rfind('.').filter(|&at| at > 0);
    let (stem, kind) = name.split_at(dot.unwrap_or(name.len()));
    let numbered = |n| format!("{stem} ({n}){kind}");
    (2..).map(numbered).find(free).unwrap()
}

/// Leaves out the middle, because names often differ only at the end.
fn shorten(name: &str) -> String {
    let length = name.chars().count();
    if length <= LONGEST {
        return name.to_owned();
    }
    let start = name.chars().take(LONGEST / 2);
    let end = name.chars().skip(length - (LONGEST - LONGEST / 2 - 1));
    start.chain(['…']).chain(end).collect()
}

/// Whether this HTML shows an image and no text.
fn is_lone(html: &str) -> bool {
    let mut parts = html.split('<');
    let before = parts.next().unwrap_or_default();
    let mut image = false;
    let blank = parts.all(|part| {
        let (tag, text) = part.split_once('>').unwrap_or((part, ""));
        let name = tag.split([' ', '\n', '\t', '/']).next().unwrap_or_default();
        image |= name.eq_ignore_ascii_case("img");
        text.trim().is_empty()
    });
    image && blank && before.trim().is_empty()
}
