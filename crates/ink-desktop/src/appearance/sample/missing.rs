use super::Sample;

/// The button is hidden while this is false.
pub const AVAILABLE: bool = false;

pub enum Sampler {}

pub fn start(_: impl Fn(Sample) + Send + 'static) -> Option<Sampler> {
    None
}
