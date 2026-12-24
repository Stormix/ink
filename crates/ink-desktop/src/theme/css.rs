//! CSS colours as theme files write them.

use rune::{Color, hex, oklcha_mapped};

/// Reads any literal CSS colour, fitted to sRGB.
pub fn parse(text: &str) -> Option<Color> {
    let text = text.trim().to_ascii_lowercase();
    let modern = text
        .split_once('(')
        .and_then(|(name, rest)| Some((name, rest.strip_suffix(')')?)));
    let color = match modern {
        Some((name @ ("oklch" | "oklab" | "lch" | "lab" | "hwb" | "color"), body)) => {
            function(name, body)?
        }
        _ => hex(&ink_model::parse_color(&text)?)?,
    };
    // Eight bits a channel, so a saved theme reads back equal.
    hex(&color.hex())
}

fn function(name: &str, body: &str) -> Option<Color> {
    let (body, alpha) = match body.split_once('/') {
        Some((body, alpha)) => (body, number(alpha.trim(), 1.)?.clamp(0., 1.)),
        None => (body, 1.),
    };
    let mut parts = body.split_whitespace();
    let space = if name == "color" { parts.next()? } else { name };
    let parts: Vec<_> = parts.collect();
    let [a, b, c] = parts[..] else {
        return None;
    };
    let color = match space {
        "oklch" => oklcha_mapped(number(a, 1.)?, number(b, 0.4)?.max(0.), angle(c)?, alpha),
        "oklab" => {
            Color::from_oklab_mapped([number(a, 1.)?, number(b, 0.4)?, number(c, 0.4)?, alpha])
        }
        "lab" => lab(
            [number(a, 100.)?, number(b, 125.)?, number(c, 125.)?],
            alpha,
        ),
        "lch" => {
            let (chroma, hue) = (number(b, 150.)?.max(0.), angle(c)?.to_radians());
            let [a_axis, b_axis] = [chroma * hue.cos(), chroma * hue.sin()];
            lab([number(a, 100.)?, a_axis, b_axis], alpha)
        }
        "hwb" => hwb(
            angle(a)?,
            number(b, 100.)? / 100.,
            number(c, 100.)? / 100.,
            alpha,
        ),
        "srgb" => encoded([number(a, 1.)?, number(b, 1.)?, number(c, 1.)?], alpha),
        "srgb-linear" => fit(Color {
            r: number(a, 1.)?,
            g: number(b, 1.)?,
            b: number(c, 1.)?,
            a: alpha,
        }),
        "display-p3" => fit(Color::p3a(
            number(a, 1.)?,
            number(b, 1.)?,
            number(c, 1.)?,
            alpha,
        )),
        _ => return None,
    };
    [color.r, color.g, color.b]
        .iter()
        .all(|channel| channel.is_finite())
        .then_some(color)
}

/// A number, or a percentage of `whole`.
fn number(text: &str, whole: f32) -> Option<f32> {
    if text == "none" {
        return Some(0.);
    }
    let value = match text.strip_suffix('%') {
        Some(percent) => percent.parse::<f32>().ok()? / 100. * whole,
        None => text.parse().ok()?,
    };
    value.is_finite().then_some(value)
}

fn angle(text: &str) -> Option<f32> {
    // "grad" also ends in "rad".
    for (unit, degrees) in [
        ("deg", 1.),
        ("grad", 0.9),
        ("rad", 180. / std::f32::consts::PI),
        ("turn", 360.),
    ] {
        if let Some(value) = text.strip_suffix(unit) {
            return Some(number(value, 1.)? * degrees);
        }
    }
    number(text, 1.)
}

fn encoded(channels: [f32; 3], alpha: f32) -> Color {
    let [r, g, b] = channels.map(|channel| (channel.clamp(0., 1.) * 255.).round() as u8);
    Color::srgb_u8(r, g, b).alpha(alpha)
}

/// Brings an out-of-gamut colour into sRGB by lowering its chroma.
fn fit(color: Color) -> Color {
    Color::from_oklab_mapped(color.to_oklab())
}

fn hwb(hue: f32, white: f32, black: f32, alpha: f32) -> Color {
    let (white, black) = (white.clamp(0., 1.), black.clamp(0., 1.));
    if white + black >= 1. {
        return encoded([white / (white + black); 3], alpha);
    }
    let channels = [0., 8., 4.].map(|offset| {
        let k = (offset + hue / 30.).rem_euclid(12.);
        let pure = 0.5 - 0.5 * (k - 3.).min(9. - k).clamp(-1., 1.);
        pure * (1. - white - black) + white
    });
    encoded(channels, alpha)
}

/// CIE Lab, which CSS defines against a D50 white.
fn lab([l, a, b]: [f32; 3], alpha: f32) -> Color {
    let y = (l.clamp(0., 100.) + 16.) / 116.;
    let linear = |t: f32| {
        if t > 6. / 29. {
            t * t * t
        } else {
            (t - 4. / 29.) * (108. / 841.)
        }
    };
    let x = linear(y + a / 500.) * 0.964_296;
    let z = linear(y - b / 200.) * 0.825_105;
    let y = linear(y);
    fit(Color {
        r: 3.133_856 * x - 1.616_867 * y - 0.490_615 * z,
        g: -0.978_768 * x + 1.916_142 * y + 0.033_454 * z,
        b: 0.071_945 * x - 0.228_991 * y + 1.405_243 * z,
        a: alpha,
    })
}
