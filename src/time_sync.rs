use crate::Frame;

/// GGPO's `FRAME_WINDOW_SIZE`. Two thirds of a second at 60 Hz: long enough
/// that a single jittery packet cannot move the average, short enough to track
/// a real change in the link.
const FRAME_WINDOW_SIZE: usize = 40;
/// GGPO's `MIN_UNIQUE_FRAMES` — how far back the idle-input gate looks.
const MIN_UNIQUE_FRAMES: usize = 10;
/// GGPO's `MIN_FRAME_ADVANTAGE`. Below this, correcting costs more than drifting.
const MIN_FRAME_ADVANTAGE: i32 = 3;
/// GGPO's `MAX_FRAME_ADVANTAGE`. A recommendation is a *stall*, so an unbounded
/// one turns a bad estimate into a visible freeze.
const MAX_FRAME_ADVANTAGE: i32 = 9;

#[derive(Debug)]
pub(crate) struct TimeSync {
    local: [i32; FRAME_WINDOW_SIZE],
    remote: [i32; FRAME_WINDOW_SIZE],
    /// Recent local input payloads, for the idle gate. Slots are reused, so
    /// this stops allocating after the first `MIN_UNIQUE_FRAMES` frames.
    last_inputs: [Vec<u8>; MIN_UNIQUE_FRAMES],
}

impl Default for TimeSync {
    fn default() -> Self {
        Self {
            local: [0; FRAME_WINDOW_SIZE],
            remote: [0; FRAME_WINDOW_SIZE],
            last_inputs: Default::default(),
        }
    }
}

impl TimeSync {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn advance_frame(
        &mut self,
        frame: Frame,
        input: &[u8],
        local_adv: i32,
        remote_adv: i32,
    ) {
        self.local[frame as usize % self.local.len()] = local_adv;
        self.remote[frame as usize % self.remote.len()] = remote_adv;
        let slot = &mut self.last_inputs[frame as usize % MIN_UNIQUE_FRAMES];
        slot.clear();
        slot.extend_from_slice(input);
    }

    /// Raw estimate of how many frames ahead of the peer we are.
    ///
    /// Reported as-is for diagnostics; [`Self::recommend_frame_delay`] is what
    /// decides whether to act on it.
    pub(crate) fn average_frame_advantage(&self) -> i32 {
        // average local and remote frame advantages
        let local_sum: i32 = self.local.iter().sum();
        let local_avg = local_sum as f32 / self.local.len() as f32;
        let remote_sum: i32 = self.remote.iter().sum();
        let remote_avg = remote_sum as f32 / self.remote.len() as f32;

        // meet in the middle
        ((remote_avg - local_avg) / 2.0).round() as i32
    }

    /// Frames the caller should stall, or `0` for "do nothing".
    ///
    /// Mirrors GGPO's `recommend_frame_wait_duration`: only act when both sides
    /// agree we are the one ahead, ignore differences too small to be worth a
    /// stall, and never recommend more than [`MAX_FRAME_ADVANTAGE`].
    ///
    /// `require_idle_input` is GGPO's gate for not stalling while the player is
    /// mid-input. GGPO ships with it disabled (an `XXX` in `RecommendFrameDelay`
    /// notes it should be configurable), but a dropped frame in the middle of a
    /// motion input is exactly what a fighting game cannot afford, so we enable
    /// it. Waiting for the stick to settle also means the stall lands where it
    /// is least likely to be felt.
    pub(crate) fn recommend_frame_delay(&self, require_idle_input: bool) -> i32 {
        let advantage = self.average_frame_advantage();

        // Not ahead, or not far enough ahead to be worth correcting.
        if advantage < MIN_FRAME_ADVANTAGE {
            return 0;
        }

        if require_idle_input && !self.input_is_idle() {
            return 0;
        }

        advantage.min(MAX_FRAME_ADVANTAGE)
    }

    /// True when every recorded input in the window is identical.
    ///
    /// A partially filled ring counts as not idle, which suppresses
    /// recommendations for the first `MIN_UNIQUE_FRAMES` frames — where the
    /// advantage average is not meaningful yet anyway.
    fn input_is_idle(&self) -> bool {
        let first = &self.last_inputs[0];
        self.last_inputs.iter().all(|i| i == first)
    }
}

// #########
// # TESTS #
// #########

#[cfg(test)]
mod sync_layer_tests {

    use super::*;

    /// Fill the window with a steady advantage and a held (unchanging) input.
    fn steady(local_adv: i32, remote_adv: i32) -> TimeSync {
        let mut time_sync = TimeSync::default();
        for i in 0..60 {
            time_sync.advance_frame(i, &[0xAA], local_adv, remote_adv);
        }
        time_sync
    }

    #[test]
    fn test_advance_frame_no_advantage() {
        assert_eq!(steady(0, 0).average_frame_advantage(), 0);
    }

    #[test]
    fn test_advance_frame_local_advantage() {
        assert_eq!(steady(5, -5).average_frame_advantage(), -5);
    }

    #[test]
    fn test_advance_frame_small_remote_advantage() {
        assert_eq!(steady(-1, 1).average_frame_advantage(), 1);
    }

    #[test]
    fn test_advance_frame_remote_advantage() {
        assert_eq!(steady(-4, 4).average_frame_advantage(), 4);
    }

    #[test]
    fn test_advance_frame_big_remote_advantage() {
        assert_eq!(steady(-40, 40).average_frame_advantage(), 40);
    }

    /// Differences under `MIN_FRAME_ADVANTAGE` are not worth a stall.
    #[test]
    fn small_advantage_is_not_worth_correcting() {
        for adv in 0..MIN_FRAME_ADVANTAGE {
            let ts = steady(-adv, adv);
            assert_eq!(ts.average_frame_advantage(), adv);
            assert_eq!(ts.recommend_frame_delay(true), 0, "adv={adv}");
        }
        let ts = steady(-MIN_FRAME_ADVANTAGE, MIN_FRAME_ADVANTAGE);
        assert_eq!(ts.recommend_frame_delay(true), MIN_FRAME_ADVANTAGE);
    }

    /// Being behind must never produce a recommendation to wait.
    #[test]
    fn being_behind_never_recommends_a_wait() {
        for adv in 1..50 {
            assert_eq!(
                steady(adv, -adv).recommend_frame_delay(false),
                0,
                "adv={adv}"
            );
        }
    }

    /// A wild advantage estimate must not turn into a multi-second freeze.
    #[test]
    fn recommendation_is_capped() {
        for adv in [10, 40, 200, 10_000] {
            let ts = steady(-adv, adv);
            assert!(ts.average_frame_advantage() >= MAX_FRAME_ADVANTAGE);
            assert_eq!(
                ts.recommend_frame_delay(true),
                MAX_FRAME_ADVANTAGE,
                "adv={adv}"
            );
        }
    }

    /// The gate must refuse to stall while the player is working the stick.
    #[test]
    fn idle_gate_blocks_while_input_changes() {
        let mut ts = TimeSync::default();
        for i in 0..60 {
            // A different payload every frame: a motion input in progress.
            ts.advance_frame(i, &[i as u8], -9, 9);
        }
        assert_eq!(ts.recommend_frame_delay(true), 0, "gate should block");
        assert_eq!(
            ts.recommend_frame_delay(false),
            MAX_FRAME_ADVANTAGE,
            "ungated recommendation should still fire"
        );
    }

    /// A single changed frame anywhere in the window is enough to block.
    #[test]
    fn idle_gate_blocks_on_one_recent_change() {
        for changed in 0..MIN_UNIQUE_FRAMES {
            let mut ts = TimeSync::default();
            for i in 0..60u32 {
                ts.advance_frame(i as Frame, &[0xAA], -9, 9);
            }
            // Overwrite exactly one slot in the idle window.
            let frame = (60 - MIN_UNIQUE_FRAMES + changed) as Frame;
            ts.advance_frame(frame, &[0xBB], -9, 9);
            assert_eq!(ts.recommend_frame_delay(true), 0, "changed={changed}");
        }
    }

    /// A held input is idle: pressing forward for ten frames still lets the
    /// session correct its drift.
    #[test]
    fn held_input_counts_as_idle() {
        assert_eq!(
            steady(-9, 9).recommend_frame_delay(true),
            MAX_FRAME_ADVANTAGE
        );
    }

    /// Nothing is recommended before the idle window has been filled once.
    #[test]
    fn cold_window_recommends_nothing() {
        let mut ts = TimeSync::default();
        for i in 0..(MIN_UNIQUE_FRAMES as Frame - 1) {
            ts.advance_frame(i, &[0xAA], -9, 9);
        }
        assert_eq!(ts.recommend_frame_delay(true), 0);
    }
}
