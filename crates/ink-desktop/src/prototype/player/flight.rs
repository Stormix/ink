use super::{
    El, Ink, Live, Player, Point, Tx, Viewport, header_height, ink, keep_focus, settings,
    show_room, within,
};
use crate::wet::Spring;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Route {
    Open,
    Expand,
    Shrink,
    Close,
}

impl Route {
    fn leaving(self) -> bool {
        matches!(self, Self::Shrink | Self::Close)
    }
}

pub(super) struct Flight {
    route: Route,
    spring: Spring,
    last: f64,
    start: [f32; 2],
    zoom: f32,
    offset: Live<[f32; 2]>,
    scale: Live<f32>,
    alpha: Live<f32>,
}

impl Flight {
    fn show(&self) {
        let t = self.spring.at.clamp(0., 1.);
        self.offset.set(self.start.map(|x| x * (1. - t)));
        self.scale.set(self.zoom + (1. - self.zoom) * t);
        self.alpha.set((t * 2.).min(1.));
    }
}

pub(super) fn animate(player: &Player, view: El) -> El {
    let Some(flight) = &player.flight else {
        return view;
    };
    view.origin(0.5, 0.5)
        .live_scale(&flight.scale)
        .live_offset(&flight.offset)
        .live_opacity(&flight.alpha)
}

pub(super) fn leaving(s: &Ink) -> bool {
    s.ext
        .prototype
        .player
        .as_ref()
        .and_then(|p| p.flight.as_ref())
        .is_some_and(|flight| flight.route.leaving())
}

pub(super) fn begin(s: &mut Ink, tx: &mut Tx, route: Route) -> bool {
    if settings::reduced_motion() || ink().wet.is_none() {
        return false;
    }
    let Some(player) = &s.ext.prototype.player else {
        return false;
    };
    if player.watch.is_some() || player.tape.is_some() || player.is_lost() {
        return false;
    }
    let screen = player.session.screen();
    let Some(item) = player.scene.get(screen) else {
        return false;
    };
    let [w, h] = player.size;
    let [x, y] = within(s, player.place, player.size);
    let floating = [x + w / 2., y + header_height() + h / 2.];
    let size = [item.local.width.max(1.), item.local.height.max(1.)];
    let small = Viewport::new(player.size, player.display).ratio(size);
    let (to, scale) = if player.expanded {
        let room = show_room(s.view.size);
        (
            [room.x + room.w / 2., room.y + room.h / 2.],
            Viewport::new([room.w, room.h], player.display).ratio(size),
        )
    } else {
        (floating, small)
    };
    let (from, source) = if matches!(route, Route::Expand | Route::Shrink) {
        (floating, small)
    } else if let Some(item) = s.shown().item(screen).filter(|item| item.visible) {
        let center = s.view.to_screen(Point {
            x: item.bounds.x + item.bounds.width / 2.,
            y: item.bounds.y + item.bounds.height / 2.,
        });
        if !(0..2).all(|axis| (0. ..=s.view.size[axis]).contains(&center[axis])) {
            return false;
        }
        (center, s.view.camera.zoom)
    } else {
        return false;
    };
    let backwards = route.leaving();
    let mut spring = Spring::new(
        if backwards { 1. } else { 0. },
        if backwards { [260., 31.] } else { [210., 25.] },
    );
    spring.goal = if backwards { 0. } else { 1. };
    let mut flight = Flight {
        route,
        spring,
        last: tx.clock(),
        start: [from[0] - to[0], from[1] - to[1]],
        zoom: (source / scale.max(0.01)).clamp(0.08, 3.),
        offset: Live::new([0.; 2]),
        scale: Live::new(1.),
        alpha: Live::new(1.),
    };
    let player = s.ext.prototype.player.as_mut().unwrap();
    if let Some(previous) = &player.flight
        && backwards
        && matches!(
            (previous.route, route),
            (Route::Open, Route::Close) | (Route::Expand, Route::Shrink)
        )
    {
        flight.spring.at = previous.spring.at;
        flight.spring.speed = previous.spring.speed;
    }
    flight.show();
    player.flight = Some(flight);
    tx.wake_at(tx.clock());
    true
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let Some(player) = &mut s.ext.prototype.player else {
        return false;
    };
    let Some(flight) = &mut player.flight else {
        return false;
    };
    let dt = (now - flight.last).clamp(0., 0.064) as f32;
    flight.last = now;
    if ink().wet.is_some() && !settings::reduced_motion() && flight.spring.step(dt, 0.001) {
        flight.show();
        tx.wake_at(now);
        return false;
    }
    let route = flight.route;
    player.flight = None;
    match route {
        Route::Close => s.ext.prototype.player = None,
        Route::Shrink => {
            player.expanded = false;
            keep_focus(tx);
        }
        Route::Open | Route::Expand => {}
    }
    true
}
