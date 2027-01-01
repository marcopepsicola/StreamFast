# release 1.5.0 (off-plan; branch release/1.5.0 from 0d6c520)
- `clear_saved_home` bumps `generation` (late answers refilled Home). Callers: 2 logout paths already bumped; 3 refusal paths re-enter via `connect()` (clears queue/flags).
- `saved_start.rs`: late `CatalogLoaded` after refusal, red before the fix (:916), green after; state-printing messages at the two CI failure points.
- macOS: cause unknown. Windows run of the retry test: pointer over `Resume`, no held rows. No wait lengthened.
- `cargo test` exit 0: 1277 passed, 12 ignored (hand-run timing tests). `--smoke-test` passed (scratch APPDATA/LOCALAPPDATA).
- Unproven: Linux (race not reproduced on Linux), macOS.
