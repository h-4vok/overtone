# Overtone

A Windows 11 x64 recorder for meetings. Start from the tray, the desktop, a terminal, Codex or Claude Code. All five control the same session. No account or upload is required.

![Overtone desktop — both sources selected](docs/menu.png)

## Record

Install the x64 setup program or extract the portable ZIP. Keep both executables together. Open **overtone-desktop.exe**. On Windows you need the Microsoft Edge WebView2 runtime.

1. In **Settings → General**, choose the output folder and default source. In **Audio**, leave each endpoint on System default or choose a specific microphone and playback device.
2. Choose **Microphone**, **System** or **Both**. Start with the orange button, a left click on the tray icon, or Ctrl+Alt+R. The tray menu also lets you switch sources and exit. The other shortcuts start unassigned.
3. Enter a title and optional participants before or during capture. Minimizing an active session shows the draggable HUD. Expand it to check both meters. Select **Restore** in either HUD layout to return to the main window. The HUD requests capture exclusion from Windows by default. Verify with your screen-sharing application.
4. Stop to finalize the MP3. If a required value is missing, the audio stays safe under a provisional name. Choose **Later** to start the next meeting and finish naming the previous one separately.

The recorder mixes to 48 kHz mono at 128 kbps by default. Its worker writes incremental MP3 data to a unique `.part` file. Stop drains the encoder and closes the file. A second pass over the meeting is unnecessary. If the application terminates unexpectedly, restart it to recover the nonempty partial file. Check recovered recordings before use. Recovery cannot restore unflushed samples.

## File naming

The default template is compatible with Recording Assistant. Point both applications at the same folder if you intend to route completed meetings to that processor. For a local-only workflow, use a separate folder. Overtone does not transcribe recordings.

```text
Recording_{yyyyMMdd}_{HHmmss}[ - {title}][ - {participants}]
Recording_20261222_143000 - Daily Standup - Ana, Juan.mp3
```

The timestamp is local start time. Empty optional segments disappear with their separators. Use comma-separated names. The default template reserves the separator ` - `. Extra segments or a different date prefix may be incompatible with other tools. Existing recordings are never overwritten.

Under **File naming**, change the order, add a text, list or select field, and choose which fields are required. The live preview shows the result. Other tokens include `{date}`, `{time}`, `{source}`, `{duration}`, `{counter}`, `{yyyy-MM-dd}` and `{HHmmss}`.

## Terminal

From the installation directory, use PowerShell. Add that directory to your user PATH to run `overtone` from anywhere.

```powershell
.\overtone.exe devices
.\overtone.exe start --source both --title "Daily Standup" --participants "Ana, Juan"
.\overtone.exe --json status
.\overtone.exe pause
.\overtone.exe resume
.\overtone.exe update --title "Platform Daily Standup"
.\overtone.exe stop
.\overtone.exe finish --id <pending-id> --title "Planning"
```

Use `mic`, `system` or `both`. Supply additional template values with repeated `--field key=value` arguments. Commands print JSON. Pass `--json` for compact output. Failed commands exit nonzero. The first request can launch the tray process without showing the main window.

## MCP

Use the absolute path to the CLI to register a local stdio server. Run these commands from the installation directory.

```powershell
$exe = (Resolve-Path .\overtone.exe).Path
codex mcp add overtone -- $exe mcp
claude mcp add --transport stdio --scope user overtone -- $exe mcp
```

Tools include `start`, `status`, `devices`, `update`, `pause`, `resume`, `stop`, and `finish`. A start tool call accepts arguments such as `{"source":"both","fields":{"title":"Planning","participants":"Ana, Juan"}}`. Stopping the MCP host leaves the recorder running. Only configure clients you trust to control audio capture. The desktop listens on Windows loopback with a per-process token under the current user's local app data. Local settings, suggestions and pending metadata are stored under `%LOCALAPPDATA%\Overtone`.

## Develop on Windows

Install stable Rust MSVC, Visual Studio C++ Build Tools with Windows SDK, WebView2, Bun, PowerShell 7 and a current Node LTS runtime for tooling. Bun manages dependencies and runs scripts.

```powershell
rustup component add rustfmt clippy llvm-tools-preview
cargo install cargo-llvm-cov --locked
bun install --frozen-lockfile
bunx playwright install chromium
bun run tauri dev
```

Run `bun run check` for the [verification suite](docs/verification.md). Use `bun run package` after it passes to create the installer, portable archive and checksums in `artifacts/release`. The portable edition uses the same user settings as the installer. Disable launch at sign-in before moving a portable copy.

## License

MIT. See [third-party notices](THIRD_PARTY.md) for bundled dependencies. Overtone is an independent project and is unaffiliated with other software of the same name.
