# Elofight fork notes

- Upstream: https://github.com/gschup/ggrs
- Production branch for emufight: **elofight-0.13.0** (based on upstream `main` at
  `0cda022`, which is `v0.13.0` plus late-spectator and caught-up disconnect fixes)
- `main` tracks upstream fork default

## Upstream already covers (do not re-port)

These were Elofight patches on `elofight-0.10.2` that landed upstream before 0.13:

- Prediction-barrier `advance_frame` returns its request list (`advance_rollback_frame`)
- Malformed / hostile input packets are dropped with `warn!` instead of asserting
- `on_quality_reply` uses `saturating_sub`
- Desync checksum compare runs before the sync layer advances
- Spectator catch-up / late spectators
- `QualityReport.frame_advantage` widened to `i16` (replaces our old `i8` panic path)

## Elofight patches on top of 0.13

1. **Emscripten time**: `clock::millis_since_epoch` uses `SystemTime` on Emscripten
   (and everywhere except browser wasm), instead of `js_sys::Date`.
2. **Virtual clock** (`src/clock.rs`): `start_virtual_clock` / `advance_virtual_clock` /
   `stop_virtual_clock` so disconnect, keep-alive, and ping can be driven by test
   time. Protocol and session timers call `clock::now()` instead of `Instant::now()`.
3. **GGPO time sync** (`src/time_sync.rs`): window 40, `MAX_FRAME_ADVANTAGE` 9,
   `MIN_FRAME_ADVANTAGE` 3, and a `MIN_UNIQUE_FRAMES` idle-input gate so stalls cannot
   land mid-motion. `check_wait_recommendation` uses the gated recommendation; raw
   `average_frame_advantage` stays available for diagnostics.
4. **One-way RTT cap**: `update_local_frame_advantage` caps one-way ping at 250 ms
   and clamps the advantage into `i16` before it reaches `QualityReport`.
5. **InputAck piggyback**: skip the standalone `InputAck` while an ack-bearing
   `Input` is imminent; resume after `ACK_PIGGYBACK_WINDOW` (50 ms) so a stalled
   sender still keeps the peer alive.
6. **`send_pending_output` payload bound**: encode as many pending frames as fit
   `MAX_PAYLOAD` (467) instead of asserting they all fit; contiguity failure is a
   `debug_assert!` plus a skipped send in release.

## Wire / API notes for emufight

- `Config::Input` is serde (+ `Default`), not `bytemuck::Pod`.
- `Config` requires `type InputPredictor` (use `PredictRepeatLast`).
- `NetworkStats::kbps_sent` is gone; `network_stats()` can return `NotEnoughData`.
- `SessionBuilder::with_num_players` returns `Result`.
- Input wire format changed in 0.12 — peers must run the same GGRS major line.
