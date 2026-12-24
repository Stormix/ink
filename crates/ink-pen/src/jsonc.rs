/// Removes `//` and `/* */` comments, which Pen files may contain, and keeps line numbers.
pub fn strip(text: &str) -> String {
    enum State {
        Plain,
        Text,
        Line,
        Block,
    }
    let mut state = State::Plain;
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match state {
            State::Plain => match (c, chars.peek()) {
                ('/', Some('/')) => {
                    state = State::Line;
                    out.push(' ');
                }
                ('/', Some('*')) => {
                    chars.next();
                    state = State::Block;
                    out.push_str("  ");
                }
                _ => {
                    if c == '"' {
                        state = State::Text;
                    }
                    out.push(c);
                }
            },
            State::Text => {
                out.push(c);
                match c {
                    '\\' => out.extend(chars.next()),
                    '"' => state = State::Plain,
                    _ => {}
                }
            }
            State::Line => {
                if c == '\n' {
                    state = State::Plain;
                    out.push(c);
                }
            }
            State::Block => {
                if c == '\n' {
                    out.push(c);
                } else if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    state = State::Plain;
                }
            }
        }
    }
    out
}
