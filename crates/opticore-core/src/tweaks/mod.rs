//! The catalogue of tweaks. Each tweak lives in its own file and is listed
//! in [`all`].

use crate::tweak::Tweak;

/// Every tweak the application offers, in display order.
pub fn all() -> &'static [&'static dyn Tweak] {
    &[]
}

/// Looks a tweak up by id.
pub fn find(id: &str) -> Option<&'static dyn Tweak> {
    all().iter().copied().find(|t| t.id() == id)
}
