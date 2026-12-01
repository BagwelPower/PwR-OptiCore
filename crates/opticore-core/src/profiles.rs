//! Optimisation profiles. Choosing a profile only *suggests* tweaks; the
//! user reviews the list before anything is applied.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileId {
    /// Default; low-risk tweaks only.
    Balanced,
    Gaming,
    LowEnd,
    Privacy,
}

impl ProfileId {
    pub const ALL: [ProfileId; 4] = [
        ProfileId::Balanced,
        ProfileId::Gaming,
        ProfileId::LowEnd,
        ProfileId::Privacy,
    ];

    pub fn name_key(self) -> &'static str {
        match self {
            ProfileId::Balanced => "profile.balanced",
            ProfileId::Gaming => "profile.gaming",
            ProfileId::LowEnd => "profile.low_end",
            ProfileId::Privacy => "profile.privacy",
        }
    }
}
