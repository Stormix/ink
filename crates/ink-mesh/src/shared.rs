use crate::{
    Look, Model, Picture, Quality, View,
    renderer::{Renderer, check_size},
};
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// How long the processor draws before the GPU gets another try.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Shared {
    renderer: Option<Renderer>,
    /// When the GPU failed, while the processor stands in.
    failed: Option<Instant>,
}

/// Blocking. Draws with the renderer everything in this program shares, which starts the first
/// time and keeps what it needs to draw the same model again for as long as the model is held.
pub fn draw(
    model: &Arc<Model>,
    view: &View,
    size: [u32; 2],
    quality: Quality,
    look: Look,
) -> Result<Picture, String> {
    static SHARED: Mutex<Shared> = Mutex::new(Shared {
        renderer: None,
        failed: None,
    });
    check_size(size)?;
    let mut shared = SHARED.lock().unwrap_or_else(|poisoned| {
        // One that panicked while drawing may be half done, so it is not used again.
        SHARED.clear_poison();
        let mut shared = PoisonError::into_inner(poisoned);
        *shared = Shared::default();
        shared
    });
    if shared.failed.is_some_and(|at| at.elapsed() > PATIENCE) {
        *shared = Shared::default();
    }
    if let Some(mut current) = shared.renderer.take()
        && let Ok(picture) = current.draw(model, view, size, quality, look)
    {
        shared.renderer = Some(current);
        return Ok(picture);
    }
    // A driver update or a sleeping laptop takes the GPU away. Start over, and draw on the
    // processor when the GPU still can't.
    let start = |renderer: Result<Renderer, String>| {
        let mut renderer = renderer?;
        let picture = renderer.draw(model, view, size, quality, look)?;
        Ok((renderer, picture))
    };
    let (renderer, picture) = if shared.failed.is_none()
        && let Ok(drawn) = start(Renderer::new())
    {
        drawn
    } else {
        let drawn = start(Renderer::software()).map_err(|error: String| error)?;
        // Starting and drawing can take longer than the GPU gets to recover.
        shared.failed.get_or_insert_with(Instant::now);
        drawn
    };
    shared.renderer = Some(renderer);
    Ok(picture)
}
