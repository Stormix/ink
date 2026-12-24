//! Sums typed into number fields, such as `(100-8)/2`.

/// The value of a number or a sum. Accepts a decimal comma and a trailing `%`, `°` or `px`.
pub fn number(text: &str) -> Option<f32> {
    let text = text.trim();
    let text = ["%", "°", "px"]
        .iter()
        .find_map(|unit| text.strip_suffix(unit))
        .unwrap_or(text);
    // Longer text can't be a field value, and the limit keeps nested brackets shallow.
    if text.is_empty() || text.len() > 200 {
        return None;
    }
    let mut sum = Sum {
        rest: text.trim_end(),
    };
    let value = sum.terms()?;
    sum.skip();
    let value = value as f32;
    (sum.rest.is_empty() && value.is_finite()).then_some(value)
}

/// Several values separated by spaces or commas. A sum may hold spaces: `10 + 2 8` is 12 and 8.
pub fn list(text: &str) -> Option<Vec<f32>> {
    let mut parts = vec![String::new()];
    let mut depth = 0;
    let mut chars = text.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        let last = parts.last_mut()?;
        if depth > 0 || !(c == ',' || c.is_whitespace()) {
            last.push(c);
            continue;
        }
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        if c != ',' && chars.peek() == Some(&',') {
            continue;
        }
        let mut ahead = chars.clone();
        // An operator with a space after it joins two numbers; `-4` after a space starts one.
        let joins =
            ahead.next().is_some_and(is_operator) && ahead.next().is_some_and(char::is_whitespace);
        if c == ',' || !(joins || last.ends_with(is_operator)) {
            parts.push(String::new());
        }
    }
    parts.iter().map(|part| number(part)).collect()
}

fn is_operator(c: char) -> bool {
    matches!(c, '+' | '-' | '−' | '*' | '×' | '/' | '÷')
}

struct Sum<'a> {
    rest: &'a str,
}

impl Sum<'_> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn take(&mut self, options: &[char]) -> Option<char> {
        self.skip();
        let next = self.rest.chars().next().filter(|c| options.contains(c))?;
        self.rest = &self.rest[next.len_utf8()..];
        Some(next)
    }

    fn terms(&mut self) -> Option<f64> {
        let mut total = self.factors()?;
        while let Some(sign) = self.take(&['+', '-', '−']) {
            let next = self.factors()?;
            total += if sign == '+' { next } else { -next };
        }
        Some(total)
    }

    fn factors(&mut self) -> Option<f64> {
        let mut total = self.value()?;
        while let Some(sign) = self.take(&['*', '×', '/', '÷']) {
            let next = self.value()?;
            if matches!(sign, '*' | '×') {
                total *= next;
            } else {
                total /= next;
            }
        }
        Some(total)
    }

    fn value(&mut self) -> Option<f64> {
        if let Some(sign) = self.take(&['+', '-', '−']) {
            let value = self.value()?;
            return Some(if sign == '+' { value } else { -value });
        }
        if self.take(&['(']).is_some() {
            let value = self.terms()?;
            self.take(&[')'])?;
            return Some(value);
        }
        self.skip();
        let end = self
            .rest
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
            .unwrap_or(self.rest.len());
        let (digits, rest) = self.rest.split_at(end);
        self.rest = rest;
        digits.replace(',', ".").parse().ok()
    }
}
