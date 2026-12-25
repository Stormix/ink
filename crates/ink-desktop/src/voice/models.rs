use std::{fs::File, io, time::Duration};

use ink_voice::models::{Host, Model};
use rune_update::{model::Checksum, transport::copy_verified};

use crate::appearance::fetch;

/// A stalled download ends by itself, so this only bounds a very slow one.
const TIME: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Web;

impl Host for Web {
    fn fetch(
        &self,
        url: &str,
        from: u64,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<bool, String> {
        fetch::file(url, from, TIME, take)
    }

    fn matches(&self, file: File, model: &Model) -> Result<bool, String> {
        let sum = Checksum::from_hex_sha256(&model.sha256).map_err(|error| error.to_string())?;
        Ok(copy_verified(file, &mut io::sink(), model.size, sum, |_, _| {}).is_ok())
    }
}
