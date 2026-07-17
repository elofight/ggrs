# Elofight fork notes

- Upstream: https://github.com/gschup/ggrs
- Production branch for emufight: **elofight-0.10.2** (based on tag `v0.10.2`)
- `main` tracks upstream fork default

## Patches

1. Emscripten: use `SystemTime` instead of `js_sys::Date`
2. Desync detection runs at start of `advance_frame`
3. Explicit `Drain<'_, _>` lifetimes
4. Spectator catch-up: `frame_to_send <= last_saved_frame`
