# BUTTno

BUTTno is an independent Rust desktop application for internet radio monitoring, streaming, and recording. It is built with `eframe` and `egui`, uses native audio capture through `cpal`, and supports Icecast/Shoutcast source streaming with MP3 or WAV output.

BUTTno is not affiliated with, endorsed by, or sponsored by BUTTM. It does not include BUTTM source code, binaries, icons, screenshots, manuals, or other proprietary assets.

## Status

Version 0.1.0 is a functional prototype, not a complete BUTTM replacement. The main window, managers, audio player, mixer, effects panel, scheduler, persistent configuration, and light/dark themes are implemented. Several advanced Pro features remain UI or configuration placeholders.

## Implemented features

- Multi-station streaming state and timers
- Icecast and Shoutcast HTTP source connections
- MP3 encoding through LAME
- WAV streaming and WAV recording
- Microphone capture and live level meters
- Current-song metadata updates
- Station, server, and encoder managers
- Dual-deck local audio player
- Show list, library, and soundboard
- Mixer faders, mute, monitor, and crossfader controls
- Built-in effects panel with master gain, compressor, and limiter processing
- Scheduler for streaming, recording, and show actions
- Persistent JSON configuration
- System, light, and dark themes

## Not implemented yet

- AAC, Opus, Vorbis, and FLAC streaming encoders
- RTMP streaming
- BUTTno Link transport
- VST3 plugin hosting
- MIDI control engine
- Network control listener
- Listener-count polling
- Automatic reconnect and silence/signal automation
- macOS Keychain credential storage
- Code signing, notarization, and installer packaging

The interface labels these limitations instead of claiming full feature parity.

## Requirements

- macOS on Apple Silicon or Intel
- Rust 1.88 or newer
- LAME MP3 encoder library

Install LAME with Homebrew:

```bash
brew install mp3lame
```

The app needs microphone permission for capture, streaming, and recording. If access is denied, it reports the error and uses silence so the interface remains testable.

## Build and run

```bash
cargo build --release
cargo run --release
```

Development checks:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Basic workflow

1. Open **Servers** and add your Icecast or Shoutcast source server.
2. Open **Encoders** and select or create an encoder.
3. Open **Stations** and assign a server and encoder to each station.
4. Return to the main window and select **Connect** or **Connect all**.
5. Edit **Current song** and select **Update** to send metadata.
6. Select **Start** in the Recording panel to create a WAV file.
7. Open **Settings → Misc → Theme** to choose System, Light, or Dark.

The default theme follows macOS. A manual choice overrides the system until changed back.

## Configuration

Configuration is stored at:

```text
~/Library/Application Support/BUTTno/config.json
```

Recordings default to:

```text
~/Music/BUTTno recordings
```

The current prototype stores server passwords and access tokens as plaintext in the JSON configuration. Do not share this file. Move credentials to the macOS Keychain before using real production accounts.

## Architecture

- `src/main.rs`: application entry point and native window options
- `src/app.rs`: application state, main window, station actions, player, and scheduler logic
- `src/audio.rs`: microphone capture, DSP, level metering, and MP3 encoding
- `src/engine.rs`: streaming, metadata, recording, and connection testing
- `src/model.rs`: configuration models, defaults, and persistence
- `src/widgets.rs`: theme palettes, icons, meters, waveforms, and shared controls
- `src/windows.rs`: managers, settings, player, mixer, effects, and scheduler windows

## Open-source ethics and rights review

### Verdict

**Conditionally eligible, but not ready to publish as-is.**

The independently written Rust code can be released as open source after rebranding, license selection, third-party notice generation, and credential-security work. Publishing it as a direct BUTTM clone under the current name and visual identity would create avoidable trademark, trade-dress, and user-confusion risks.

This section is an engineering ethics review, not legal advice.

### Current checklist

| Check                          | Status               | Notes                                                                                                                         |
| ------------------------------ | -------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Original Rust implementation   | Pass                 | No BUTTM source code is included.                                                                                             |
| Proprietary binaries or assets | Pass                 | No BUTTM app bundle, icons, screenshots, or manuals are in the repository.                                                    |
| Protocol interoperability      | Pass with conditions | Icecast, Shoutcast, RTMP, MP3, AAC, Opus, Vorbis, FLAC, and WAV are technical standards or generic formats.                   |
| Affiliation disclosure         | Pass                 | The README states that BUTTno is independent and not endorsed.                                                                |
| Product name                   | Needs change         | `BUTTno` is visibly derivative of `BUTTM`. Choose a neutral original name before a public launch.                             |
| Visual identity                | Needs review         | The layout references a commercial product. Use an original composition, icon, and brand system.                              |
| Third-party design document    | Excluded             | `DESIGN (12).md` is a user-supplied Copilot Money reference and is ignored by Git. Do not redistribute it without permission. |
| Credential handling            | Needs fix            | Passwords and tokens are currently stored in plaintext JSON.                                                                  |
| Project license                | Missing              | No license is currently granted to users.                                                                                     |
| Dependency notices             | Needs work           | Generate third-party notices before distributing binaries or source archives.                                                 |
| Feature claims                 | Pass                 | Unsupported Pro features are disclosed as not implemented.                                                                    |

### Dependency license obligations

Most dependencies use permissive MIT, Apache-2.0, BSD, ISC, Zlib, or Unicode licenses. The following need explicit attention:

- `mp3lame-encoder` and `mp3lame-sys`: LGPL-3.0. Distributions that link LAME must satisfy the LGPL, including source availability and relinking requirements where applicable.
- `symphonia` and its codec/format crates: MPL-2.0. Unmodified dependency use is generally compatible with permissive project licenses. Modifications to MPL files must be published under the MPL.
- `epaint_default_fonts`: includes font licenses such as OFL-1.1 and the Ubuntu Font License. Preserve the required notices when distributing fonts.
- `encoding_rs`: includes BSD-3-Clause obligations.
- `r-efi`: includes LGPL-2.1-or-later on relevant targets.

Use a tool such as `cargo-about` or `cargo-deny` to generate and verify a third-party notice file before release.

## Recommended license

No license has been selected yet. For original BUTTno code, MIT or Apache-2.0 are reasonable permissive choices. Dependency licenses continue to apply independently, especially LGPL-3.0 and MPL-2.0.

Adding a project license does not grant rights to third-party trademarks, copyrighted assets, or proprietary documentation.
