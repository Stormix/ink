//! Discover launchers without starting a program or modifying the user's settings.
pub(super) use ink_provider::program::catalog::configured;
use ink_provider::{Provider, program};

pub(super) fn discover() -> Vec<Provider> {
    program::catalog::discover(|agent| {
        program::find(agent.command).or_else(|| {
            let root = ink_owner::Library::default_root().ok()?;
            program::managed::package(agent, &root)?.verified_path()
        })
    })
}
