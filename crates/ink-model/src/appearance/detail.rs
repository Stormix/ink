use serde::{Deserialize, Serialize};

/// How closely a shader is drawn. The lighter ones work out fewer pixels and blend between them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderDetail {
    #[default]
    Full,
    Balanced,
    Light,
}

impl ShaderDetail {
    pub const ALL: [Self; 3] = [Self::Full, Self::Balanced, Self::Light];

    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Balanced => "balanced",
            Self::Light => "light",
        }
    }

    /// How many pixels share one result along each side.
    pub fn step(self) -> u32 {
        match self {
            Self::Full => 1,
            Self::Balanced => 2,
            Self::Light => 4,
        }
    }

    pub(super) fn is_full(&self) -> bool {
        *self == Self::Full
    }
}
