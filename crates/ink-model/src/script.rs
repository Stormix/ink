use super::*;

/// The script behind a frame's layers, kept so the user can change its inputs and run it again.
/// Opening a document never runs it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Generated {
    pub name: String,
    pub source: String,
    pub inputs: BTreeMap<String, Value>,
}

impl Generated {
    pub const MAX_SOURCE: usize = 256 * 1024;

    pub fn validate(&self) -> Result<(), String> {
        if self.name.len() > 256 || self.source.len() > Self::MAX_SOURCE {
            return Err("a script is limited to 256 KiB and its name to 256 bytes".into());
        }
        let size = |value: &Value| value.as_str().map_or(0, str::len);
        let scalar = |value: &Value| !value.is_array() && !value.is_object();
        if self.inputs.len() > 64
            || !self.inputs.values().all(scalar)
            || self.inputs.values().map(size).sum::<usize>() > Self::MAX_SOURCE
        {
            return Err("a script takes up to 64 plain input values".into());
        }
        Ok(())
    }
}
