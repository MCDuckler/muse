//! Threads outside GPUI (MPRIS, the Desk's door, the tray) asking the window for
//! something: raise it, show a page, redraw. They set flags; the window's watch loop
//! (main.rs, every 50 ms) takes them.
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

static RAISE: AtomicBool = AtomicBool::new(false);
static REPAINT: AtomicBool = AtomicBool::new(false);
static QUIT: AtomicBool = AtomicBool::new(false);
static PAGE: Mutex<Option<String>> = Mutex::new(None);

#[derive(Clone, Copy, Default)]
pub struct Wake;

impl Wake {
    pub fn raise(&self) {
        RAISE.store(true, Ordering::Relaxed);
    }
    pub fn repaint(&self) {
        REPAINT.store(true, Ordering::Relaxed);
    }
    /// Quit WetOwl (the tray's Quit).
    #[allow(dead_code)]
    pub fn quit(&self) {
        QUIT.store(true, Ordering::Relaxed);
    }
    #[allow(dead_code)]
    pub fn page(&self, page: &str) {
        *PAGE.lock().unwrap_or_else(|e| e.into_inner()) = Some(page.to_owned());
    }
}

/// What was asked since the last look: raise, repaint, a page.
pub fn take() -> (bool, bool, Option<String>) {
    let page = PAGE.lock().unwrap_or_else(|e| e.into_inner()).take();
    (RAISE.swap(false, Ordering::Relaxed), REPAINT.swap(false, Ordering::Relaxed), page)
}

/// A raise asked for and not yet taken (with no window open, the app opens one).
pub fn raise_pending() -> bool {
    RAISE.load(Ordering::Relaxed)
}

/// Quit asked for (once).
pub fn take_quit() -> bool {
    QUIT.swap(false, Ordering::Relaxed)
}
