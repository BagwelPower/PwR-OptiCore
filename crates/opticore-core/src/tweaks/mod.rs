//! The catalogue of tweaks. Each tweak lives in its own file and is listed
//! in [`all`]. Every entry is documented in `docs/TWEAKS.md`.

pub mod background;
pub mod background_apps;
pub mod game_dvr;
pub mod game_mode;
pub mod maintenance;
pub mod power_plan;
pub mod privacy;
pub mod services;
pub mod visual_effects;

use crate::tweak::Tweak;

static ALL: [&dyn Tweak; 21] = [
    &power_plan::HighPerformance,
    &power_plan::UltimatePerformance,
    &game_mode::GameMode,
    &game_dvr::GameDvrOff,
    &background_apps::BackgroundApps,
    &background::EDGE_STARTUP_BOOST,
    &background::EDGE_BACKGROUND,
    &background::WIDGETS,
    &background::NEWS_AND_INTERESTS,
    &services::MAPS_BROKER,
    &services::PCA,
    &visual_effects::ReduceAnimations,
    &visual_effects::BestPerformance,
    &privacy::AdvertisingId,
    &privacy::TailoredExperiences,
    &privacy::ActivityHistory,
    &privacy::TELEMETRY_REQUIRED,
    &privacy::TELEMETRY_OFF,
    &privacy::DiagTrackService,
    &privacy::TelemetryTasks,
    &maintenance::ScheduledMaintenance,
];

/// Every tweak the application offers, in display order.
pub fn all() -> &'static [&'static dyn Tweak] {
    &ALL
}

/// Looks a tweak up by id.
pub fn find(id: &str) -> Option<&'static dyn Tweak> {
    all().iter().copied().find(|t| t.id() == id)
}
