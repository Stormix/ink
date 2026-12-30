//! Draws on a thread of its own, so a slow GPU never holds up the editor.

use crate::{Model, Picture, Quality, Renderer, View, renderer::check_size};
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
};

/// A picture to draw. A newer order for the same place replaces one that hasn't started.
#[derive(Clone)]
pub struct Order {
    /// Where the picture goes, such as the id of a layer.
    pub place: String,
    /// Orders for a place count up, so an older picture can be told from a newer one.
    pub number: u64,
    pub model: Arc<Model>,
    pub view: View,
    pub size: [u32; 2],
    pub quality: Quality,
}

#[derive(Default)]
struct Desk {
    orders: Mutex<Orders>,
    changed: Condvar,
}

#[derive(Default)]
struct Orders {
    waiting: VecDeque<Order>,
    closed: bool,
}

impl Desk {
    fn lock(&self) -> MutexGuard<'_, Orders> {
        self.orders.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next(&self) -> Option<Order> {
        let idle = |orders: &mut Orders| orders.waiting.is_empty() && !orders.closed;
        let orders = self.changed.wait_while(self.lock(), idle);
        let mut orders = orders.unwrap_or_else(PoisonError::into_inner);
        if orders.closed {
            return None;
        }
        // Someone is dragging what a draft is for, and a final can wait until they let go.
        let is_draft = |order: &Order| order.quality == Quality::Draft;
        let first = orders.waiting.iter().position(is_draft).unwrap_or(0);
        orders.waiting.remove(first)
    }
}

/// Dropping it stops the thread once the picture it is drawing is done, without waiting for that.
pub struct Studio(Arc<Desk>);

impl Studio {
    /// `done` runs on the drawing thread, and can still run once after the studio is dropped.
    pub fn open(
        done: impl Fn(Order, Result<Picture, String>) + Send + 'static,
    ) -> io::Result<Self> {
        let desk = Arc::new(Desk::default());
        let from = desk.clone();
        thread::Builder::new()
            .name("ink-mesh".into())
            .spawn(move || {
                let mut renderer = None;
                while let Some(order) = from.next() {
                    let picture = draw(&mut renderer, &order);
                    done(order, picture);
                }
            })?;
        Ok(Self(desk))
    }

    pub fn ask(&self, order: Order) {
        let mut orders = self.0.lock();
        // Keep its turn, so dragging one view can't starve another.
        match orders.waiting.iter_mut().find(|o| o.place == order.place) {
            Some(waiting) => *waiting = order,
            None => orders.waiting.push_back(order),
        }
        self.0.changed.notify_one();
    }

    /// Forgets what a place still waits for.
    pub fn cancel(&self, place: &str) {
        self.0.lock().waiting.retain(|order| order.place != place);
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.changed.notify_one();
    }
}

/// A driver update or a sleeping laptop takes the GPU away, so a failure gets one fresh start.
fn draw(renderer: &mut Option<Renderer>, order: &Order) -> Result<Picture, String> {
    check_size(order.size)?;
    let attempt = |renderer: &mut Renderer| {
        renderer.draw(&order.model, &order.view, order.size, order.quality)
    };
    if let Some(mut current) = renderer.take()
        && let Ok(picture) = attempt(&mut current)
    {
        *renderer = Some(current);
        return Ok(picture);
    }
    let mut fresh = Renderer::new()?;
    let picture = attempt(&mut fresh)?;
    *renderer = Some(fresh);
    Ok(picture)
}
