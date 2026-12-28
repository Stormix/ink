/// Reads a CSS color as `#RRGGBB`, or `#RRGGBBAA` when it is translucent. Understands hex codes,
/// names, `rgb()`, `hsl()`, `oklab()` and `oklch()`, in both the comma and the space notation.
/// Colors outside sRGB lose chroma until they fit.
pub fn parse_color(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(digits) = text.strip_prefix('#') {
        return hex(digits);
    }
    if let Some((name, rest)) = text.split_once('(') {
        return function(name, rest.strip_suffix(')')?);
    }
    if text == "transparent" {
        return Some("#00000000".into());
    }
    let index = NAMES
        .binary_search_by(|(name, _)| (*name).cmp(&text))
        .ok()?;
    Some(format!("#{:06X}", NAMES[index].1))
}

fn hex(digits: &str) -> Option<String> {
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut digits: String = match digits.len() {
        3 | 4 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => digits.to_owned(),
        _ => return None,
    };
    digits.make_ascii_uppercase();
    if digits.len() == 8 && digits.ends_with("FF") {
        digits.truncate(6);
    }
    Some(format!("#{digits}"))
}

fn function(name: &str, body: &str) -> Option<String> {
    let (channels, alpha) = arguments(body)?;
    let alpha = alpha.map_or(Some(1.), |text| fraction(text, 1.))?;
    let [r, g, b] = match name {
        "rgb" | "rgba" => {
            let mut out = [0.; 3];
            for (value, text) in out.iter_mut().zip(channels) {
                *value = fraction(text, 255.)?;
            }
            out
        }
        "hsl" | "hsla" => {
            let [h, s, l] = channels;
            // Saturation and lightness are percentages, and newer CSS lets the sign go.
            hsl(angle(h)?, fraction(s, 100.)?, fraction(l, 100.)?)
        }
        "oklab" => {
            let [l, a, b] = channels;
            fitted(fraction(l, 1.)?, signed(a, 0.4)?, signed(b, 0.4)?)
        }
        "oklch" => {
            let [l, c, h] = channels;
            let chroma = signed(c, 0.4)?.max(0.);
            let (sin, cos) = angle(h)?.to_radians().sin_cos();
            fitted(fraction(l, 1.)?, chroma * cos, chroma * sin)
        }
        _ => return None,
    };
    let byte = |value: f32| (value * 255.).round() as u8;
    let (r, g, b, a) = (byte(r), byte(g), byte(b), byte(alpha));
    Some(if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    })
}

/// Splits `1, 2, 3, 0.5` and `1 2 3 / 0.5` into three channels and an alpha.
fn arguments(body: &str) -> Option<([&str; 3], Option<&str>)> {
    if body.contains(',') {
        let parts: Vec<_> = body.split(',').map(str::trim).collect();
        return match parts[..] {
            [a, b, c] => Some(([a, b, c], None)),
            [a, b, c, alpha] => Some(([a, b, c], Some(alpha))),
            _ => None,
        };
    }
    let (channels, alpha) = match body.split_once('/') {
        Some((channels, alpha)) => (channels, Some(alpha.trim())),
        None => (body, None),
    };
    let parts: Vec<_> = channels.split_whitespace().collect();
    match parts[..] {
        [a, b, c] => Some(([a, b, c], alpha)),
        _ => None,
    }
}

fn number(text: &str) -> Option<f32> {
    let digits = text
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+' | b'e'));
    text.parse().ok().filter(|v: &f32| digits && v.is_finite())
}

/// A percentage, or a plain number out of `whole`, as 0 to 1.
fn fraction(text: &str, whole: f32) -> Option<f32> {
    if text == "none" {
        return Some(0.);
    }
    let value = match text.strip_suffix('%') {
        Some(percent) => number(percent)? / 100.,
        None => number(text)? / whole,
    };
    Some(value.clamp(0., 1.))
}

/// A number that can be negative, or a percentage of `whole`.
fn signed(text: &str, whole: f32) -> Option<f32> {
    if text == "none" {
        return Some(0.);
    }
    match text.strip_suffix('%') {
        Some(percent) => Some(number(percent)? / 100. * whole),
        None => number(text),
    }
}

/// Oklab as linear sRGB, which is outside 0 to 1 for colors a screen may not have.
pub(super) fn linear(l: f32, a: f32, b: f32) -> [f32; 3] {
    let cube = |value: f32| value * value * value;
    let long = cube(l + 0.396_337_78 * a + 0.215_803_76 * b);
    let medium = cube(l - 0.105_561_346 * a - 0.063_854_17 * b);
    let short = cube(l - 0.089_484_18 * a - 1.291_485_5 * b);
    [
        4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_94 * short,
        -1.268_438 * long + 2.609_757_4 * medium - 0.341_319_4 * short,
        -0.004_196_086_3 * long - 0.703_418_6 * medium + 1.707_614_7 * short,
    ]
}

/// The nearest sRGB color with the same lightness and hue.
pub(super) fn fitted(l: f32, a: f32, b: f32) -> [f32; 3] {
    let fits = |share: f32| {
        linear(l, a * share, b * share)
            .iter()
            .all(|channel| (-0.0005..=1.0005).contains(channel))
    };
    let mut share = 1.;
    if !fits(share) {
        let (mut low, mut high) = (0., 1.);
        for _ in 0..20 {
            let middle = (low + high) / 2.;
            if fits(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        share = low;
    }
    linear(l, a * share, b * share).map(|channel| {
        let channel = channel.clamp(0., 1.);
        if channel <= 0.003_130_8 {
            channel * 12.92
        } else {
            1.055 * channel.powf(1. / 2.4) - 0.055
        }
    })
}

fn angle(text: &str) -> Option<f32> {
    if text == "none" {
        return Some(0.);
    }
    const UNITS: [(&str, f32); 4] = [
        ("deg", 1.),
        ("grad", 0.9),
        ("rad", 180. / std::f32::consts::PI),
        ("turn", 360.),
    ];
    let unit = UNITS
        .iter()
        .find_map(|(unit, degrees)| Some((text.strip_suffix(unit)?, *degrees)));
    let (value, degrees) = unit.unwrap_or((text, 1.));
    Some((number(value)? * degrees).rem_euclid(360.))
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> [f32; 3] {
    let reach = saturation * lightness.min(1. - lightness);
    [0., 8., 4.].map(|offset| {
        let k = (offset + hue / 30.) % 12.;
        lightness - reach * (k - 3.).min(9. - k).clamp(-1., 1.)
    })
}

/// CSS named colors, sorted for the search.
const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xF0F8FF),
    ("antiquewhite", 0xFAEBD7),
    ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4),
    ("azure", 0xF0FFFF),
    ("beige", 0xF5F5DC),
    ("bisque", 0xFFE4C4),
    ("black", 0x000000),
    ("blanchedalmond", 0xFFEBCD),
    ("blue", 0x0000FF),
    ("blueviolet", 0x8A2BE2),
    ("brown", 0xA52A2A),
    ("burlywood", 0xDEB887),
    ("cadetblue", 0x5F9EA0),
    ("chartreuse", 0x7FFF00),
    ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50),
    ("cornflowerblue", 0x6495ED),
    ("cornsilk", 0xFFF8DC),
    ("crimson", 0xDC143C),
    ("cyan", 0x00FFFF),
    ("darkblue", 0x00008B),
    ("darkcyan", 0x008B8B),
    ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xA9A9A9),
    ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B),
    ("darkolivegreen", 0x556B2F),
    ("darkorange", 0xFF8C00),
    ("darkorchid", 0x9932CC),
    ("darkred", 0x8B0000),
    ("darksalmon", 0xE9967A),
    ("darkseagreen", 0x8FBC8F),
    ("darkslateblue", 0x483D8B),
    ("darkslategray", 0x2F4F4F),
    ("darkslategrey", 0x2F4F4F),
    ("darkturquoise", 0x00CED1),
    ("darkviolet", 0x9400D3),
    ("deeppink", 0xFF1493),
    ("deepskyblue", 0x00BFFF),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1E90FF),
    ("firebrick", 0xB22222),
    ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22),
    ("fuchsia", 0xFF00FF),
    ("gainsboro", 0xDCDCDC),
    ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700),
    ("goldenrod", 0xDAA520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xADFF2F),
    ("grey", 0x808080),
    ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4),
    ("indianred", 0xCD5C5C),
    ("indigo", 0x4B0082),
    ("ivory", 0xFFFFF0),
    ("khaki", 0xF0E68C),
    ("lavender", 0xE6E6FA),
    ("lavenderblush", 0xFFF0F5),
    ("lawngreen", 0x7CFC00),
    ("lemonchiffon", 0xFFFACD),
    ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080),
    ("lightcyan", 0xE0FFFF),
    ("lightgoldenrodyellow", 0xFAFAD2),
    ("lightgray", 0xD3D3D3),
    ("lightgreen", 0x90EE90),
    ("lightgrey", 0xD3D3D3),
    ("lightpink", 0xFFB6C1),
    ("lightsalmon", 0xFFA07A),
    ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xB0C4DE),
    ("lightyellow", 0xFFFFE0),
    ("lime", 0x00FF00),
    ("limegreen", 0x32CD32),
    ("linen", 0xFAF0E6),
    ("magenta", 0xFF00FF),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66CDAA),
    ("mediumblue", 0x0000CD),
    ("mediumorchid", 0xBA55D3),
    ("mediumpurple", 0x9370DB),
    ("mediumseagreen", 0x3CB371),
    ("mediumslateblue", 0x7B68EE),
    ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC),
    ("mediumvioletred", 0xC71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xF5FFFA),
    ("mistyrose", 0xFFE4E1),
    ("moccasin", 0xFFE4B5),
    ("navajowhite", 0xFFDEAD),
    ("navy", 0x000080),
    ("oldlace", 0xFDF5E6),
    ("olive", 0x808000),
    ("olivedrab", 0x6B8E23),
    ("orange", 0xFFA500),
    ("orangered", 0xFF4500),
    ("orchid", 0xDA70D6),
    ("palegoldenrod", 0xEEE8AA),
    ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE),
    ("palevioletred", 0xDB7093),
    ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9),
    ("peru", 0xCD853F),
    ("pink", 0xFFC0CB),
    ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F),
    ("royalblue", 0x4169E1),
    ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072),
    ("sandybrown", 0xF4A460),
    ("seagreen", 0x2E8B57),
    ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D),
    ("silver", 0xC0C0C0),
    ("skyblue", 0x87CEEB),
    ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xFFFAFA),
    ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4),
    ("tan", 0xD2B48C),
    ("teal", 0x008080),
    ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347),
    ("turquoise", 0x40E0D0),
    ("violet", 0xEE82EE),
    ("wheat", 0xF5DEB3),
    ("white", 0xFFFFFF),
    ("whitesmoke", 0xF5F5F5),
    ("yellow", 0xFFFF00),
    ("yellowgreen", 0x9ACD32),
];
