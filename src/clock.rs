//! Time source for GGRS protocol timers (disconnect, keep-alive, ping).
//!
//! Production uses the real clock. Tests may freeze time on the current thread
//! and advance it in lock-step with a virtual network simulator.

use instant::{Duration, Instant};
use std::cell::RefCell;

struct VirtualClock {
    base: Instant,
    offset: Duration,
    epoch_ms: u128,
}

thread_local! {
    static CLOCK: RefCell<Option<VirtualClock>> = const { RefCell::new(None) };
}

fn wall_millis() -> u128 {
    #[cfg(all(target_arch = "wasm32", not(target_os = "emscripten")))]
    {
        js_sys::Date::new_0().get_time() as u128
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_os = "emscripten"))))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("Time went backwards")
            .as_millis()
    }
}

pub(crate) fn now() -> Instant {
    CLOCK.with(|c| match c.borrow().as_ref() {
        Some(v) => v.base + v.offset,
        None => Instant::now(),
    })
}

pub(crate) fn millis_since_epoch() -> u128 {
    CLOCK.with(|c| match c.borrow().as_ref() {
        Some(v) => v.epoch_ms,
        None => wall_millis(),
    })
}

/// Freeze GGRS timers on this thread at the current wall time.
///
/// [`advance_virtual_clock`] then moves disconnect/ping time without waiting.
/// Call [`stop_virtual_clock`] when the test finishes (also done when a virtual
/// [`crate`] network simulator is dropped from emufight).
pub fn start_virtual_clock() {
    CLOCK.with(|c| {
        *c.borrow_mut() = Some(VirtualClock {
            base: Instant::now(),
            offset: Duration::ZERO,
            epoch_ms: wall_millis(),
        });
    });
}

/// Add `dt` to the frozen clock. No-op if virtual time is not active.
pub fn advance_virtual_clock(dt: Duration) {
    CLOCK.with(|c| {
        if let Some(v) = c.borrow_mut().as_mut() {
            v.offset = v.offset.saturating_add(dt);
            v.epoch_ms = v.epoch_ms.saturating_add(dt.as_millis());
        }
    });
}

/// Return this thread to the real wall clock.
pub fn stop_virtual_clock() {
    CLOCK.with(|c| {
        *c.borrow_mut() = None;
    });
}

/// Whether this thread is using a frozen clock.
pub fn virtual_clock_active() -> bool {
    CLOCK.with(|c| c.borrow().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_clock_advances_without_sleep() {
        start_virtual_clock();
        let a = now();
        let ms0 = millis_since_epoch();
        advance_virtual_clock(Duration::from_millis(250));
        let b = now();
        assert!(b.duration_since(a) >= Duration::from_millis(250));
        assert!(millis_since_epoch() >= ms0 + 250);
        stop_virtual_clock();
        assert!(!virtual_clock_active());
    }
}
