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

impl ProfileId {
    pub fn description_key(self) -> &'static str {
        match self {
            ProfileId::Balanced => "profile.balanced.desc",
            ProfileId::Gaming => "profile.gaming.desc",
            ProfileId::LowEnd => "profile.low_end.desc",
            ProfileId::Privacy => "profile.privacy.desc",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }
}

/// Tweaks a profile suggests on this system: tagged with the profile and
/// supported here. "Balanced" only ever suggests low-risk tweaks.
pub fn suggestions(
    profile: ProfileId,
    os: &crate::os::OsInfo,
) -> Vec<&'static dyn crate::tweak::Tweak> {
    crate::tweaks::all()
        .iter()
        .copied()
        .filter(|t| t.profiles().contains(&profile))
        .filter(|t| t.support(os).is_supported())
        .filter(|t| profile != ProfileId::Balanced || t.risk() == crate::tweak::Risk::Low)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::{Edition, OsInfo};
    use crate::tweak::Risk;

    #[test]
    fn balanced_is_low_risk_only_and_every_profile_suggests_something() {
        let os = OsInfo::sample(22631, Edition::Pro);
        for p in ProfileId::ALL {
            assert!(!suggestions(p, &os).is_empty(), "{p:?} suggests nothing");
        }
        assert!(
            suggestions(ProfileId::Balanced, &os)
                .iter()
                .all(|t| t.risk() == Risk::Low)
        );
    }
}
