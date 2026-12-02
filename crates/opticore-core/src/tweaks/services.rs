//! Service start types (PROJE.md "servis optimizasyonu").
//!
//! Deliberately tiny and conservative: services are only switched from
//! Automatic to **Manual** (never Disabled), so Windows or an app can still
//! start them when needed. Each entry is backed by Microsoft's "Guidance on
//! disabling system services on Windows Server with Desktop Experience".
//! That guidance is written for Windows Server 2016, not for Windows 10/11;
//! we only use entries it marks "OK to disable" and only go as far as
//! Manual, which is weaker than what it allows. The gain is small — fewer
//! services running after start-up, visible in the before/after report —
//! and the descriptions say so.

use crate::Result;
use crate::i18n::tr;
use crate::journal::Transaction;
use crate::os::OsInfo;
use crate::profiles::ProfileId;
use crate::sys::System;
use crate::sys::services::{ServiceConfig, StartType};
use crate::tweak::{Category, Risk, Support, Tweak, TweakStatus};

pub struct OnDemandService {
    id: &'static str,
    service: &'static str,
    key: &'static str,
    risk: Risk,
    profiles: &'static [ProfileId],
}

/// Downloaded Maps Manager: "started on-demand by applications accessing
/// downloaded maps"; guidance: OK to disable.
pub static MAPS_BROKER: OnDemandService = OnDemandService {
    id: "services.maps_broker_manual",
    service: "MapsBroker",
    key: "maps_broker",
    risk: Risk::Low,
    profiles: &[ProfileId::LowEnd],
};

/// Program Compatibility Assistant; guidance: OK to disable. On a client PC
/// it shows compatibility help for old programs, so it is medium risk and
/// not in any profile.
pub static PCA: OnDemandService = OnDemandService {
    id: "services.pca_manual",
    service: "PcaSvc",
    key: "pca",
    risk: Risk::Medium,
    profiles: &[],
};

impl Tweak for OnDemandService {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> String {
        tr(&format!("tweak.service.{}.name", self.key))
    }
    fn description(&self) -> String {
        tr(&format!("tweak.service.{}.desc", self.key))
    }
    fn category(&self) -> Category {
        Category::Performance
    }
    fn risk(&self) -> Risk {
        self.risk
    }
    fn profiles(&self) -> &'static [ProfileId] {
        self.profiles
    }
    fn support(&self, _os: &OsInfo) -> Support {
        Support::Supported
    }
    fn status(&self, sys: &System) -> Result<TweakStatus> {
        Ok(match sys.services.config(self.service)? {
            Some(c) if matches!(c.start_type, StartType::Manual | StartType::Disabled) => {
                TweakStatus::Applied
            }
            Some(_) => TweakStatus::NotApplied,
            None => TweakStatus::Unknown,
        })
    }
    fn apply(&self, tx: &mut Transaction<'_>) -> Result<()> {
        match tx.system().services.config(self.service)? {
            // Only Automatic is changed; anything else is left as it is.
            Some(c) if c.start_type == StartType::Automatic => tx.set_service_config(
                self.service,
                ServiceConfig {
                    start_type: StartType::Manual,
                    delayed_auto_start: false,
                },
            ),
            Some(_) => Ok(()),
            None => Err(crate::sys::SysError::NotFound {
                target: self.service.into(),
            }
            .into()),
        }
    }
    fn technical_details(&self) -> Vec<String> {
        vec![format!(
            "Service {}: start type Automatic -> Manual (not stopped, not disabled)",
            self.service
        )]
    }
}
