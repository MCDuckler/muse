//! The pages that come over the booth: the keys, the settings, PLAN A SET, the controllers,
//! following rekordbox (apps/wetowl-desk/src/overlays.rs, set_page.rs, controllers.rs,
//! rekordbox.rs).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Keys,
    Settings,
    /// PLAN A SET.
    Set,
    /// The controllers: what is plugged in, its controls, the monitor.
    Controllers,
    /// Following rekordbox: on and off, what it needs, how it goes.
    Rekordbox,
}
