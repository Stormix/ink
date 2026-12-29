use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use ink_review::capture::{BADGE_HEIGHT as HEIGHT, BADGE_WIDTH as WIDTH, Mark};

const BLUE: Rgba<u8> = Rgba([28, 54, 158, 255]);
const WHITE: Rgba<u8> = Rgba([255; 4]);

pub(crate) fn overlay(png: &[u8], marks: &[Mark]) -> Result<Vec<u8>, String> {
    let mut image = image::load_from_memory_with_format(png, ImageFormat::Png)
        .map_err(|error| error.to_string())?
        .into_rgba8();
    let mut leaders = Vec::with_capacity(marks.len());
    for mark in marks {
        let x = mark.label.x.round() as u32;
        let y = mark.label.y.round() as u32;
        if !(1..=99).contains(&mark.number)
            || image.width().saturating_sub(x) < WIDTH
            || image.height().saturating_sub(y) < HEIGHT
        {
            return Err(format!("Invalid capture label {}", mark.number));
        }
        let rect = mark.bounds;
        let left = (rect.x.floor() as u32).min(image.width() - 1);
        let top = (rect.y.floor() as u32).min(image.height() - 1);
        let right = ((rect.x + rect.width).ceil() as u32).clamp(left + 1, image.width()) - 1;
        let bottom = ((rect.y + rect.height).ceil() as u32).clamp(top + 1, image.height()) - 1;
        outline(&mut image, left, top, right, bottom, BLUE);
        if right - left >= 2 && bottom - top >= 2 {
            outline(&mut image, left + 1, top + 1, right - 1, bottom - 1, WHITE);
        }

        let center = (x + WIDTH / 2, y + HEIGHT / 2);
        let px = center.0.clamp(left, right);
        let py = center.1.clamp(top, bottom);
        // A label inside its layer still needs a leader to the nearest edge.
        let target = [(left, py), (right, py), (px, top), (px, bottom)]
            .into_iter()
            .min_by_key(|&(x, y)| center.0.abs_diff(x) + center.1.abs_diff(y))
            .unwrap();
        leaders.push((center, target));
    }
    for (center, target) in leaders {
        leader(&mut image, center, target);
    }
    for mark in marks {
        badge(&mut image, mark);
    }
    let mut result = Cursor::new(Vec::new());
    image
        .write_to(&mut result, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(result.into_inner())
}

fn outline(image: &mut RgbaImage, left: u32, top: u32, right: u32, bottom: u32, color: Rgba<u8>) {
    for x in left..=right {
        image.put_pixel(x, top, color);
        image.put_pixel(x, bottom, color);
    }
    for y in top..=bottom {
        image.put_pixel(left, y, color);
        image.put_pixel(right, y, color);
    }
}

fn leader(image: &mut RgbaImage, (x, y): (u32, u32), (tx, ty): (u32, u32)) {
    let dx = x.abs_diff(tx);
    let dy = y.abs_diff(ty);
    let steps = dx.max(dy).max(1);
    let (ox, oy) = if dx >= dy { (0, 1) } else { (1, 0) };
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let lerp = |a: u32, b: u32| (a as f32 + (b as f32 - a as f32) * t).round() as u32;
        let (px, py) = (lerp(x, tx), lerp(y, ty));
        image.put_pixel(px.saturating_sub(ox), py.saturating_sub(oy), WHITE);
        if let Some(pixel) = image.get_pixel_mut_checked(px + ox, py + oy) {
            *pixel = WHITE;
        }
        image.put_pixel(px, py, BLUE);
    }
}

const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

fn badge(image: &mut RgbaImage, mark: &Mark) {
    let x = mark.label.x.round() as u32;
    let y = mark.label.y.round() as u32;
    for row in 0..HEIGHT {
        for col in 0..WIDTH {
            let border = row == 0 || row == HEIGHT - 1 || col == 0 || col == WIDTH - 1;
            image.put_pixel(x + col, y + row, if border { WHITE } else { BLUE });
        }
    }
    let mut digit = |left: u32, number: usize| {
        for row in 0..10u32 {
            for col in 0..6 {
                if DIGITS[number][row as usize / 2] & (0b100 >> (col / 2)) != 0 {
                    image.put_pixel(left + col, y + 2 + row, WHITE);
                }
            }
        }
    };
    if mark.number < 10 {
        digit(x + 7, mark.number);
    } else {
        digit(x + 3, mark.number / 10);
        digit(x + 11, mark.number % 10);
    }
}
