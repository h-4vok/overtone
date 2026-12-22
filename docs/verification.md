# Verification

Run `bun run check` from a clean Windows checkout after following the developer setup in the README. Both Rust and the frontend have independent 98% line-coverage gates. Statements, functions, regions and branches are different metrics. The workflow fails on lint, format, compilation, assertion or coverage failure.

| Layer | Boundary and assertions |
| --- | --- |
| Unit | Time-based mixing, bounded buffers, silence, clipping, rate conversion, dates, optional fields, validation, application state, forms and audio cues |
| Integration | Two synthetic tones enter the mixer and incremental encoder. A separate Symphonia decoder checks sample rate, channels, bitrate, duration and signal content. A synthetic CPAL host exercises endpoint changes without opening a microphone. |
| Contracts | CLI subprocesses and JSON-RPC over stdio, authentication on loopback, unsupported tools, response filtering, startup failures |
| Desktop | Windows event loop, WebView2 windows, tray actions, HUD position and size, pause, stop, pending files, startup preferences, recovery and overwrite protection. The native shell test uses temporary storage and a deterministic audio fixture. |
| UI end to end | Playwright opens the production web bundle with a deterministic IPC bridge, exercises desktop and HUD workflows, and writes screenshots under `artifacts/ui`. |
| Hardware and endurance | Opt-in tests below. Never run a loopback test on an output carrying a private conversation. |

## Hardware test

Reserve an idle secondary output, then use its exact display name. A brief low-amplitude tone plays on that device. The test decodes its own temporary recording.

```powershell
$env:OVERTONE_TEST_OUTPUT = 'Name of the reserved playback device'
cargo test --manifest-path src-tauri/Cargo.toml -p overtone_audio --test loopback -- --ignored --nocapture
```

## Accelerated endurance

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --release -p overtone_audio four_hour_mp3 -- --ignored --nocapture
```

The accelerated test feeds four simulated hours of synthetic data to two mixer channels, writes a real MP3 of about 230 MB, checks growth every ten simulated minutes and times the final drain, flush and disk sync. The input alternates long silent stretches with bursts of tone. The result measures encoder finalization. For wall-clock drift, device reconnects and sustained load, a separate real-time run is required.

## Release checks

Install the NSIS artifact on Windows and inspect its two executables. Start the CLI from a closed desktop, query devices and verify MCP discovery. Confirm the installer and ZIP hashes against SHA256SUMS.txt. Before a release, verify the active hotkey, both device selectors, a missing title, the HUD, a mixed-source meeting and the selected screen-sharing client. Never assume screen-capture exclusion works across every recording application.

With the tray closed, run `python scripts/test-cold-start.py path/to/overtone.exe` for each distribution. This checks that redirected output reaches EOF while the resident stays open. Quit the tray between runs.
