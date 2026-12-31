use super::{Drag, El, Ink, Key, Phase, Player, Tx, el, ink, play, with};

#[derive(Default)]
pub(super) struct Gesture {
    screen: String,
    origin: Option<[f32; 2]>,
    held: bool,
    last: f64,
    dy: f32,
    speed: f32,
    offset: f32,
    until: Option<f64>,
    pub(super) over: f32,
    spring: f32,
}

fn move_by(player: &mut Player, at: [f32; 2], by: f32, now: f64) {
    player.act(at, now, |session, stage, point| play::Step {
        problem: None,
        ..session.scroll(stage, point, [0., by])
    });
}

pub(super) fn drag(s: &mut Ink, d: &Drag, tx: &mut Tx) -> bool {
    let Some(player) = &mut s.ext.prototype.player else {
        return false;
    };
    if player.watch.is_some() || player.tape.is_some() || player.is_moving() || ink().wet.is_none()
    {
        return false;
    }
    let now = tx.clock();
    if d.phase == Phase::Down {
        player.scroll.speed = 0.;
        player.scroll.origin = None;
        player.scroll.held = false;
        player.scroll.over = 0.;
        player.scroll.spring = 0.;
        let at = [d.x, d.y];
        if let Some(view) = &player.view
            && view.vertical_scroll().is_some()
            && view.shot().sheets.is_empty()
            && let Some(point) = player.point(at)
            && (0. ..=view.slide().width).contains(&point.x)
            && (0. ..=view.slide().height).contains(&point.y)
            && !view.drags(point)
        {
            player.scroll.origin = Some(at);
            player.scroll.dy = 0.;
            player.scroll.last = now;
        }
        return false;
    }
    let Some(origin) = player.scroll.origin else {
        return false;
    };
    if d.phase == Phase::Up || d.cancelled() {
        let held = std::mem::take(&mut player.scroll.held);
        if d.cancelled() || now - player.scroll.last > 0.1 || !player.animates() {
            player.scroll.speed = 0.;
        }
        player.scroll.last = now;
        if held {
            tx.wake_at(now);
        } else {
            player.scroll.origin = None;
        }
        return held;
    }
    if !player.scroll.held {
        if d.dy.abs() < 5. || d.dy.abs() < d.dx.abs() || player.session.is_dragging() {
            return false;
        }
        player.session.cancel();
        player.scroll.held = true;
    }
    let Some(view) = &player.view else {
        return true;
    };
    let scale = player.ratio([view.slide().width, view.slide().height]);
    let delta = player.scroll.dy - d.dy;
    let dt = (now - player.scroll.last).max(0.005) as f32;
    player.scroll.speed = (delta / dt).clamp(-4000., 4000.);
    player.scroll.last = now;
    player.scroll.dy = d.dy;
    if player.animates()
        && let Some((offset, range)) = view.vertical_scroll()
    {
        let wanted = offset + delta / scale;
        let extra = (wanted.clamp(0., range) - wanted) * scale;
        player.scroll.over = if extra == 0. {
            0.
        } else {
            (player.scroll.over + extra * 0.35).clamp(-64., 64.)
        };
    }
    move_by(player, origin, delta / scale, now);
    true
}

pub(super) fn poll(player: &mut Player, now: f64, tx: &mut Tx) -> bool {
    let Some(view) = &player.view else {
        return false;
    };
    let Some((offset, _)) = view.vertical_scroll() else {
        player.scroll = Gesture::default();
        return false;
    };
    if player.scroll.screen != view.shot().screen || player.is_moving() {
        player.scroll = Gesture {
            screen: view.shot().screen.clone(),
            offset,
            ..Gesture::default()
        };
        return false;
    }
    let scale = player.ratio([view.slide().width, view.slide().height]);
    let motion = player.animates() && player.watch.is_none() && ink().wet.is_some();
    let scroll = &mut player.scroll;
    let mut changed = false;
    if offset != scroll.offset {
        scroll.offset = offset;
        scroll.until = Some(now + 0.5);
        changed = true;
    }
    if let Some(until) = scroll.until {
        if now >= until {
            scroll.until = None;
            changed = true;
        } else {
            tx.wake_at(until);
        }
    }
    if !motion {
        scroll.over = 0.;
        scroll.speed = 0.;
        scroll.spring = 0.;
        return changed;
    }
    if !scroll.held {
        let dt = (now - scroll.last).clamp(0., 0.032) as f32;
        scroll.last = now;
        if scroll.over.abs() > 0.1 || scroll.spring.abs() > 0.5 {
            scroll.speed = 0.;
            scroll.spring -= (240. * scroll.over + 31. * scroll.spring) * dt;
            scroll.over += scroll.spring * dt;
            tx.wake_at(now);
            return true;
        }
        changed |= scroll.over != 0.;
        scroll.over = 0.;
        scroll.spring = 0.;
        if let Some(at) = scroll.origin
            && scroll.speed.abs() > 6.
        {
            let by = scroll.speed * dt / scale;
            scroll.speed *= (-3.4 * dt).exp();
            move_by(player, at, by, now);
            if dt > 0.
                && player
                    .view
                    .as_ref()
                    .and_then(|view| view.vertical_scroll())
                    .is_none_or(|(to, _)| to == offset)
            {
                player.scroll.speed = 0.;
            }
            tx.wake_at(now);
            return true;
        }
        scroll.speed = 0.;
    }
    changed
}

pub(super) fn indicator(player: &Player) -> Option<El> {
    player.scroll.until?;
    let wet = ink().wet?;
    let view = player.view.as_ref()?;
    let (offset, range) = view.vertical_scroll()?;
    let slide = view.slide();
    let [x, y, width, height] = player.spot([slide.width, slide.height]);
    let thumb = (height * slide.height / (slide.height + range))
        .max(12.)
        .min(height);
    let top = y + offset / range * (height - thumb);
    Some(
        el().absolute(x + width - 5., top)
            .size(3., thumb)
            .fill(wet.edge),
    )
}

pub(super) fn key(s: &mut Ink, key: &Key, tx: &mut Tx) {
    with(s, |player| {
        if player.is_moving() || player.watch.is_some() || player.typing.is_some() {
            return;
        }
        let Some(view) = &player.view else { return };
        let height = view.slide().height;
        let by = match key {
            Key::Up => -90.,
            Key::Down => 90.,
            Key::PageUp => -height * 0.85,
            Key::PageDown => height * 0.85,
            Key::Home => -f32::MAX,
            Key::End => f32::MAX,
            _ => return,
        };
        let center = player.stage().map(|side| side / 2.);
        player.scroll.speed = 0.;
        move_by(player, center, by, tx.clock());
    });
}
