<p align="center">
  <img src="assets/icon.png" width="128" alt="BUTTno app icon" />
</p>

# BUTTno

[![Release](https://img.shields.io/badge/release-v0.3.6h-0a84ff?style=flat-square)](https://github.com/legionsa/BUTTno/releases/latest)
[![macOS Apple Silicon](https://img.shields.io/badge/macOS-Apple%20Silicon-1c1c1e?style=flat-square&logo=apple&logoColor=white)](#download)
[![Windows x64](https://img.shields.io/badge/Windows-x64-0078d4?style=flat-square&logo=windows11&logoColor=white)](#download)
[![License: MIT](https://img.shields.io/badge/license-MIT-1f7a35?style=flat-square)](LICENSE)
[![Downloads](https://img.shields.io/github/downloads/legionsa/BUTTno/total?style=flat-square)](https://github.com/legionsa/BUTTno/releases)

[![Download for macOS](https://img.shields.io/badge/download-macOS%20DMG-0a84ff?style=flat-square&logo=apple&logoColor=white)](#download)
[![Download for Windows](https://img.shields.io/badge/download-Windows%20exe-0078d4?style=flat-square&logo=windows11&logoColor=white)](#download)

BUTTno is an independent Rust desktop application for internet radio broadcasting, streaming, and recording. It is built with `eframe` and `egui`, captures audio with `cpal`, and implements the BUTT 1.47 feature set in its own Rust codebase, plus a broadcast delay safety feature inspired by OBS.

BUTTno is not affiliated with, endorsed by, or sponsored by BUTTM. It does not include BUTTM source code, binaries, icons, screenshots, manuals, or other proprietary assets.

## Running alongside BUTT

BUTT and BUTTno can be installed and run on the same machine without sharing application identity or data:

| Item | BUTT | BUTTno |
| --- | --- | --- |
| macOS bundle ID | BUTT's own bundle ID | `app.buttno.desktop` |
| Windows AppUserModelID | BUTT's own ID | `Legionsa.BUTTno` |
| Config | BUTT config directory | `~/Library/Application Support/BUTTno/config.json`, `%APPDATA%\BUTTno\config.json` |
| Recordings | BUTT recordings folder | `Music/BUTTno recordings` |
| Microphone permission | BUTT executable/bundle | BUTTno executable/bundle (`BUTTno` usage text) |
| Control server default | TCP/UDP port 1256 | TCP/UDP port 1257 |
| MIDI client name | BUTT | BUTTno |

If you set BUTTno's control port to 1256 manually, it will conflict with BUTT while both are running. Keep 1257 for side-by-side use, or pass `-p 1257` to `butt-client`. 

Why did we create BUTTno? We need a crucial feature such as a stream delay like in OBS. Also, a different direction over the product development.

## Download

| Platform | Download | Size | SHA-256 |
| --- | --- | --- | --- |
| macOS Apple Silicon | [BUTTno-0.3.6h.dmg](https://github.com/legionsa/BUTTno/releases/latest/download/BUTTno-0.3.6h.dmg) | 11,912,704 bytes (12 MB) | `7b9688c72e2c7cbfcdc14f218ee61c296c095103f45159fd3e28d00d71ff120b` |
| Windows x64 | [BUTTno-0.3.6h-windows-x64.exe](https://github.com/legionsa/BUTTno/releases/latest/download/BUTTno-0.3.6h-windows-x64.exe) | 27,951,616 bytes (28 MB) | `51e243b38ad7f9400a39982bb5c9f710f8522d1f53894ff5ea02f329b1a87237` |
| Checksums | [SHA256SUMS.txt](https://github.com/legionsa/BUTTno/releases/latest/download/SHA256SUMS.txt) | | |
| Update manifest | [updates.json](https://raw.githubusercontent.com/legionsa/BUTTno/main/updates.json) | | |

Local build artifacts are also written to [`dist/`](dist/):

- `dist/BUTTno-0.3.6h.dmg`
- `dist/BUTTno-0.3.6h-windows-x64.exe`
- `dist/SHA256SUMS.txt`
- `dist/updates.json`

### Verify SHA-256

```text
7b9688c72e2c7cbfcdc14f218ee61c296c095103f45159fd3e28d00d71ff120b  BUTTno-0.3.6h.dmg
51e243b38ad7f9400a39982bb5c9f710f8522d1f53894ff5ea02f329b1a87237  BUTTno-0.3.6h-windows-x64.exe
```

macOS:

```bash
shasum -a 256 -c SHA256SUMS.txt
```

Windows (Command Prompt or PowerShell):

```bat
certutil -hashfile BUTTno-0.3.6h-windows-x64.exe SHA256
```

## Code signing policy

Free code signing provided by SignPath.io, certificate by SignPath Foundation.

- **Windows**: the repository includes `.github/workflows/signpath-windows.yml` and `.signpath/artifact-configurations/windows-exe.xml` for SignPath Foundation signing on GitHub-hosted Windows runners. SignPath Foundation requires a one-time application and approval; until that is completed, the Windows executable is unsigned.
- **macOS**: the DMG is signed ad-hoc and not notarized; Apple has no free trusted code-signing or notarization path. Paid Developer ID + notarization steps are in [docs/SIGNING.md](docs/SIGNING.md).
- **Privacy policy**: [PRIVACY.md](PRIVACY.md). This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.
- **Code signing policy**: [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)
- **Committers and reviewers**: [@legionsa](https://github.com/legionsa)
- **Approvers**: [@legionsa](https://github.com/legionsa)

See [docs/SIGNING.md](docs/SIGNING.md) for the exact SignPath settings, apply checklist, and alternatives considered.

## Status

Version 0.3.6h implements the BUTT 1.47 feature set, including Icecast, Shoutcast, WebRTC (WHIP), recording, DSP, MIDI control, network control, listener statistics, automatic song metadata, the main window/Mixer/Settings workflows, and a GitHub manifest updater.

## Broadcast delay (accident safety)

The **Broadcast Delay** panel on the main window delays the outgoing streaming path while recording stays live. The value can be entered in seconds or minutes with the unit dropdown next to the number. Buffer status follows the selected unit (for example `Buffer 0.0 / 2.0 min`).

- **Enable** + delay value with a **Seconds / Minutes** dropdown (up to 600 seconds or 10 minutes): arms the delay buffer. A 5-minute delay is 300,000 ms, buffered as 6,000 blocks at the default 50 ms block size. The stream stays live but listeners hear it five minutes late once the buffer fills.
- **CUT**: discards the buffered audio immediately. Listeners hear silence while the delay refills with post-cut audio, so the accident is never broadcast. The delay remains armed afterwards.
- **Go live**: drops the delay immediately and broadcasts live.
- **Re-arm**: restarts the delay from a clean buffer, silently refilling first.
- **Mute**: mutes the outgoing stream while leaving the pipeline running.

The delay also works from the command line:

```bash
buttno -D 10        # set a 10 second broadcast delay
buttno -C           # cut the delayed broadcast buffer
```

## Updater (GitHub manifest)

Open **Settings > Updates** to check for updates, or let BUTTno check on startup. The hardcoded manifest URL is:

```text
https://raw.githubusercontent.com/legionsa/BUTTno/main/updates.json
```

The manifest contains the latest version, release notes, publish date, and platform downloads:

```json
{
  "version": "0.3.6h",
  "pub_date": "2026-12-31",
  "notes": "Release notes shown in Settings > Updates.",
  "platforms": {
    "macos": {
      "name": "BUTTno-0.3.6h.dmg",
      "url": "https://github.com/legionsa/BUTTno/releases/download/v0.3.6h/BUTTno-0.3.6h.dmg",
      "sha256": "7b9688c72e2c7cbfcdc14f218ee61c296c095103f45159fd3e28d00d71ff120b",
      "size": 11912704
    },
    "windows": {
      "name": "BUTTno-0.3.6h-windows-x64.exe",
      "url": "https://github.com/legionsa/BUTTno/releases/download/v0.3.6h/BUTTno-0.3.6h-windows-x64.exe",
      "sha256": "51e243b38ad7f9400a39982bb5c9f710f8522d1f53894ff5ea02f329b1a87237",
      "size": 27951616
    }
  }
}
```

When a newer version is found, **Download update** downloads the platform asset to `Downloads/BUTTno Updates`, verifies its SHA-256 checksum and byte size, and refuses the file on any mismatch. **Open installer** opens the verified DMG on macOS or the verified exe on Windows. The manifest URL is fixed to the official GitHub repository and is not editable in the app.

To publish a release, upload the DMG, exe, and `SHA256SUMS.txt` to the GitHub release, then update `updates.json` on `main` with the new version, notes, sizes, and SHA-256 values.

## Credential handling

Sensitive values are encrypted at rest instead of being written as plaintext JSON:

- Server passwords and WebRTC bearer tokens
- Network control token
- Application lock password
- BUTTno Link password

`Config::save` encrypts these fields with ChaCha20-Poly1305 using a random nonce per value and stores them as `enc:v1:<base64>` values. The 256-bit key is generated on first use into `credentials.key` next to the config file with owner-only permissions (`0600` on macOS/Linux). `Config::load` decrypts them in memory. Existing plaintext configs keep working and are migrated to encrypted values on the next save. Copy `credentials.key` with the config when moving or backing up settings; losing the key makes stored secrets unrecoverable. The file is listed in `.gitignore`.

Local prefill defaults are read at build time from the gitignored `.local/prefill.json`. Both packaging scripts set `BUTTNO_PUBLIC_BUILD=1` by default, which skips that file so public release binaries never contain local credentials. Local debug builds can still use the prefill file.

## Permissions to stream

### macOS

The app bundle declares the required privacy keys in `Info.plist`:

- `NSMicrophoneUsageDescription`: capture audio for streaming and recording.
- `NSLocalNetworkUsageDescription`: streams, listener statistics, and remote control on the local network.
- `NSAppleEventsUsageDescription`: reads the current track from Music, Spotify, or Vox when player metadata is enabled.

On first capture, macOS prompts for microphone access. This release was launched from the packaged bundle and verified: the main level meter captured live input and no audio warning was shown. The local command server listens on `127.0.0.1:1257`. Outgoing connections to Icecast, Shoutcast, and WHIP do not need an extra macOS permission; enabling **Allow remote hosts** can trigger the Local Network prompt.

If the input level stays at silence, open **Settings > Audio > Streaming permissions** and click **Open Microphone settings**, or go to **System Settings > Privacy & Security > Microphone** and enable BUTTno. Player metadata additionally requires **Automation** permission for Music, Spotify, or Vox. Output devices used as loopback inputs need macOS 14.6 or newer and may trigger the System Audio Recording permission. The packaged app is ad-hoc signed; Gatekeeper may require right-click **Open** because it is not notarized.

### Windows

Enable **Settings > Privacy & security > Microphone > Let desktop apps access your microphone**. Windows release builds (Windows 10 and Windows 11, including 24H2/25H2) do not provide a native per-app desktop microphone prompt; the app list under that toggle is populated only after an app successfully opens the default microphone. BUTTno shows its own Microphone permission dialog on first launch on every Windows build, probes the default microphone so Windows registers BUTTno in that list, and displays the probe result and Windows build/consent/policy status in the dialog and under Settings > Audio > Streaming permissions. **Not now** closes the dialog for the session; **Open Microphone settings** launches `ms-settings:privacy-microphone`; **Retry microphone** and **Probe microphone** re-run capture and the default-microphone probe.

On laptops where WASAPI/CPAL cannot open the microphone but BUTT (PortAudio) works, BUTTno 0.3.6h automatically falls back to **Windows WMME (waveIn)**, which uses the same legacy multimedia capture path as PortAudio's MME fallback. WMME now opens with polling (CALLBACK_NULL) instead of a callback, and the fallback tries all supported WMME formats compactly. If a WASAPI capture stream starts but delivers no frames for 1.5 seconds, the watchdog switches that input to WMME. The Windows primary input list also shows every WMME input explicitly as `[Windows WMME]` so a working microphone can be selected even if WASAPI enumeration fails. All CPAL input sample formats are supported (8/16/24/32/64-bit integer and 32/64-bit float); WMME uses 16-bit PCM at 48/44.1 kHz. A `[Loopback]` output device is silent when nothing is playing, so choose a real microphone input for voice.

**If both WASAPI and WMME fail with `MMRESULT 11` (`MMSYSERR_INVALPARAM`) while `Let desktop apps access your microphone` is on:** Windows audio is rejecting the open request before any format is used. This is the documented signature of a security suite's microphone protection (Kaspersky, ESET, Avast, McAfee, etc.) blocking the unsigned executable, or an enterprise privacy policy that denies unsigned apps. Allow BUTTno in the security suite's microphone/application protection. If the policy only permits signed executables, the SignPath-signed build is required; code signing itself does not otherwise control ordinary Windows microphone permission. The app now surfaces this exact hint in the warning and permission dialog and triggers the dialog for WASAPI/WMME capture failures.

Windows code signing is not required for microphone access when **Let desktop apps access your microphone** is on; signing affects SmartScreen and SignPath/enterprise policy. The exe is not yet Authenticode-signed until SignPath Foundation approves the project (see [docs/SIGNING.md](docs/SIGNING.md)), so SmartScreen may warn on first launch; verify the SHA-256 checksum.

## Implemented

- **Stations**: enable/disable checkbox per station in the main list and Station Manager; disabled stations are disconnected, ignored by Connect All and Disconnect All, and cannot be connected manually.
- **Feedback**: success and failure toasts for station connections, recording, metadata, delay actions, settings save/cancel, update checks and downloads, plus the status bar log.
- **Keyboard shortcuts**: Cmd/Ctrl+Shift+C connects all enabled stations, Cmd/Ctrl+Shift+D disconnects all (with confirmation), Cmd/Ctrl+Shift+R starts recording, Cmd/Ctrl+Shift+S stops recording (with confirmation). Confirmation options are in Settings > Stream and Settings > Record; shortcuts are listed in the BUTTno Help window.
- **Main window**: full-height sidebar navigation with Hugeicons, dot-matrix display with cycleable online time, data sent, recording time, data recorded and On Air state, functional Stream/Record VU meter tabs (solid/gradient), gain slider (-24..+24 dB, double-click reset, right-click numeric entry, disable option), broadcast delay controls with Seconds/Minutes dropdown, and flat station, song-source and recording panes.
- **Interface**: Server Manager form scrolls with a fixed Save and Cancel footer so every field and action stays reachable. macOS 27 Golden Gate layout principles (full-height sidebar, flat content plane, hairline dividers, restrained Liquid Glass style on transient windows, SF Pro and SF Mono typography, dark and light appearances, accessible contrast). All icons are Hugeicons Stroke Rounded SVGs under the MIT license (see `assets/icons/LICENSE.md`).
- **App icon**: original glassmorphic squircle icon with violet broadcast waves, a glossy purple sphere, and a diagonal frosted glass capsule, stored as `assets/icon.png`, `assets/BUTTno.icns`, `assets/icon.iconset`, and `assets/BUTTno.ico`.
- **Audio**: primary/secondary input device selection with numbered input list like BUTT, including all output devices detected as `[Loopback]` capture inputs and, on Windows, explicit `[Windows WMME]` inputs plus automatic WMME fallback when WASAPI fails or delivers no frames (matching PortAudio/MME behavior used by BUTT), remember device by name or ID, device rescanning, sample-rate and buffer settings, per-input channel mapping, mono/stereo stream and recording channel modes, auto ducking, independent signal-present/silent thresholds, automatic stream/recording triggers with duration timers. Legacy plain device names and the default PCM device continue to resolve.
- **Mixer**: per-source faders (Input 1, Input 2, Audio Player, Streaming, Recording, Master), mute buttons, crossfader (left/right blend), live application, double-click reset.
- **Streaming**: Icecast (PUT with SOURCE fallback), Shoutcast 1 source protocol with Shoutcast 2 password syntax (`user:password:#streamid`), WebRTC WHIP with Opus, ICE servers and bearer tokens. Auto-reconnect modes, intro/outro files, custom listener URL/mountpoint, inline ICY metadata, expanded stream infos (`%N` and date variables), SSL/TLS with per-server certificate trust/revoke and custom CA file/folder.
- **Encoders**: MP3 (LAME), AAC-LC (pure Rust), Opus (libopus, fixed 48 kHz), Ogg Vorbis (libvorbis), FLAC and WAV. Separate encoders for streaming and recording.
- **Song metadata**: manual update, text file (first or last line), URL polling, macOS Music/Spotify/Vox player polling, update-on-change, automatic song delay, prefix/suffix, remove parentheses, uppercase, fallbacks, ICY/Shoutcast metadata updates on connect and on change.
- **Recording**: all codecs above, filename variables (`%N`, `%i`, and the full date/time table), collision handling, split every N minutes, sync-split to full hour, Split Now, automatic recording of launch, connecting, connected, disconnect, and signal/silence triggers (master Auto recording toggle, off by default), confirm-stop shortcut, overwrite, and automatic deletion of old recordings.
- **DSP**: 10-band EQ (Q=2, -15..+15 dB), dynamic compressor with aggressive mode, limiter, independent Stream/Rec routing, master gain.
- **MIDI**: CC and Note On assignments for all BUTT commands, channel (0 = all), CC/note number, learn, absolute, soft takeover, and relative modes, activity indicator.
- **Settings window**: Save and Cancel are docked in a fixed footer at the bottom of the window.
- **GUI settings**: display color with automatic contrast adjustment, VU mode, always-show VU tabs, 25-300% scaling, attached settings window, always-on-top, remembered window position/size, hidden log on startup, 5-second display cycling, start minimized, disabled gain control, show listeners, list update rate, confirm before quitting.
- **Updates**: Settings > Updates page with startup check, release notes, download, SHA-256 verification, and open installer from the hardcoded GitHub manifest.
- **Network control**: command server on port 1257 by default (TCP or UDP, local or remote with `-A`, disable with `-x`), chosen so it does not collide with BUTT on 1256; binary protocol compatible with the upstream `butt-client` and `butt` CLI when using `-p 1257`, plus text commands `-C` and `-D` for delay control.
- **Command line**: `-c`, `-L`, `-A`, `-U`, `-x`, `-p`, `-s [name]`, `-d`, `-r`, `-t`, `-n`, `-q`, `-u <song>`, `-M/-m/-O/-o <threshold>`, `-S`, `-a <address>`, and delay extensions `-C` / `-D <seconds>`.
- **Other**: dual-deck audio player with library, show list, soundboard (mixed into the Audio Player channel for stream/record), scheduler, notifications, password lock/startup lock, security options, persistent JSON configuration with legacy migration, dark/light/system themes.
- **Listener stats**: Icecast `status-json.xsl` and Shoutcast `7.html`, with custom URL or mountpoint and configurable refresh interval.
- **BUTTno Link**: shown as Coming soon and disabled; the peer protocol is not implemented.

## Not in this build / limitations

- The Windows-only BUTT agent is not applicable on macOS.
- RTMP streaming is not implemented (not part of BUTT 1.47).
- BUTTno Link peer audio transport is not implemented.
- AAC is AAC-LC only; AAC+/HE-AAC profiles are not implemented.
- MP3 afterburner and manual bandwidth are stored but not mapped; MP3 CBR/VBR/ABR, bitrate, sample rate and channels are applied.
- Interface text is English only; additional translations are not bundled. The Settings page also omits controls that have no working behavior in this build (audio monitoring, language selection, log-level filtering).
- Credentials are encrypted at rest using a per-installation `credentials.key` next to the config (owner-only permissions on Unix). The key is not stored in the OS keychain, so protect and back up both files together; anyone who can read both files can decrypt the credentials.
- The command server has no authentication layer. It binds to 127.0.0.1 by default; only enable -A / Allow remote hosts on a trusted network, and use a firewall or an authenticated tunnel when exposing it.
- The macOS DMG is ad-hoc signed and not notarized. The Windows exe is not Authenticode signed. Verify SHA-256 checksums before installation.

## Requirements

- macOS 11 or newer on Apple Silicon for the published DMG (Intel macOS can be built from source when the audio libraries are available)
- Windows 10 or 11 x64 for the published exe
- Rust 1.95 or newer for source builds

macOS source build libraries:

```bash
brew install mp3lame opus libvorbis
```

Windows cross-build from macOS uses `cargo-xwin`, LLVM (`llvm-rc`, `llvm-cvtres`), and Ninja:

```bash
brew install llvm ninja
cargo install cargo-xwin
./scripts/package_windows.sh
```

The script sets the clang flag needed by the vendored Vorbis C sources and copies the result to `dist/BUTTno-<version>-windows-x64.exe`.

## Build and run

```bash
cargo build --release
cargo run --release
```

## Package DMG

```bash
./scripts/package_dmg.sh
```

The script builds a release binary, creates a signed `dist/BUTTno.app` with the app icon and privacy usage descriptions, and packages `dist/BUTTno-<version>.dmg` using `diskutil image create`. It requires `assets/BUTTno.icns`. Without `MACOS_SIGN_IDENTITY`, the app is ad-hoc signed and not notarized. With a paid Apple Developer ID, set `MACOS_SIGN_IDENTITY` (and `MACOS_NOTARY_PROFILE` after `xcrun notarytool store-credentials`) to sign with hardened runtime, notarize, and staple the app; see [docs/SIGNING.md](docs/SIGNING.md).

Development checks:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Basic workflow

1. Open **Servers** and add your Icecast/Shoutcast/WebRTC source, then **Save**. For a Liquidsoap `input.harbor` source, set **Mountpoint** to the exact mount name from `input.harbor("...")` without a leading slash; the Source should be active on that port.
2. Open **Encoders** and choose/configure MP3, AAC, Opus, Vorbis, FLAC or WAV.
3. Open **Stations**, assign server + encoder, then **Connect**.
4. Edit **Now Playing** and press **Update** (or Enter), or configure automatic song sources in **Settings > Song update**.
5. Use **Record** to record; choose the recording encoder and filename pattern in **Settings > Record**. **Folder** opens the destination.
6. For accident protection, enable **Broadcast delay** on the main window and use **CUT** if needed.
7. Use the station checkboxes to choose which stations Connect All and Disconnect All control. Keyboard shortcuts Cmd/Ctrl+Shift+C, D, R and S are listed in the app Help window.
7. Check **Settings > Updates** for new releases and verified downloads.

## Configuration

Configuration is stored at:

```text
~/Library/Application Support/BUTTno/config.json
```

Recordings default to:

```text
~/Music/BUTTno recordings
```

Window position/size is stored in `window.json` next to the config file when **Remember main window position** is enabled. Encrypted credentials use `credentials.key` in the same directory. Exporting or sharing a config without `credentials.key` leaves encrypted secret fields unusable and they load as empty.

## Architecture

- `src/main.rs`: entry point, CLI dispatch, Windows subsystem console attachment, window options
- `src/app.rs`: application state, main window, automation, player, MIDI/control dispatch, updater state
- `src/audio.rs`: capture, mixer, DSP, metering, broadcast delay engine
- `src/encoder.rs`: MP3/AAC/Opus/Vorbis/FLAC/WAV encoders and raw Opus RTP packets
- `src/engine.rs`: Icecast/Shoutcast/WHIP streaming, recording, metadata, listener stats, filenames
- `src/control.rs`: binary/text command server and CLI client
- `src/midi.rs`: MIDI input listener and learning
- `src/model.rs`: configuration models, defaults, persistence and migration
- `src/credential.rs`: ChaCha20-Poly1305 credential encryption and key-file management
- `src/update.rs`: GitHub manifest fetch, version comparison, SHA-256 verified download
- `src/widgets.rs`: theme palettes, Hugeicons rendering, meters, waveforms, shared controls
- `src/windows.rs`: managers, settings, updates, player, mixer, effects, scheduler, log, dialogs
- `build.rs`: Windows icon, version resource, DPI manifest, and resource embedding
- `updates.json`: GitHub update manifest
- `assets/`: original app icon, Hugeicons SVG set and license
- `THIRD_PARTY_NOTICES.md`, `THIRD_PARTY_LICENSES.txt`, `scripts/generate_notices.py`: dependency inventory and license texts

## Credits and third-party notices

- **Hugeicons Core Free Icons** (MIT): interface icons in `assets/icons/`, license text in `assets/icons/LICENSE.md`.
- **Original app icon**: created for BUTTno, based on violet broadcast waves, a glossy central sphere, and a diagonal glass capsule in a glassmorphic style; distributed under the project MIT license.
- **SF Pro and SF Mono**: loaded at runtime from macOS system fonts; not redistributed.
- **Audio and protocol crates**: `cpal`, `rodio`, `symphonia`, `mp3lame-encoder`/`mp3lame-sys`, `opusic-sys`/`opus`, `vorbis_rs`/`aotuv_lancer_vorbis_sys`/`ogg_next_sys`, `oxideav-aac`, `flacenc`, `webrtc`, `reqwest`, `rustls`, `midir`, `eframe`/`egui`, `egui_extras`/`resvg`, `chacha20poly1305`, `base64`, `rand`.
- **Full dependency notices**: [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) lists every package in `Cargo.lock` with version, declared license, and repository. [`THIRD_PARTY_LICENSES.txt`](THIRD_PARTY_LICENSES.txt) contains the license texts collected from crate sources. Regenerate both with `python3 scripts/generate_notices.py`.

### Dependency license obligations

Most dependencies use permissive MIT, Apache-2.0, BSD, ISC, Zlib, or Unicode licenses. The following need explicit attention:

- `mp3lame-encoder` and `mp3lame-sys`: LGPL-3.0. Distributions that link LAME must satisfy the LGPL, including source availability and relinking requirements where applicable.
- `symphonia` and its codec/format crates: MPL-2.0. Unmodified dependency use is generally compatible with permissive project licenses. Modifications to MPL files must be published under the MPL.
- `epaint_default_fonts`: includes font licenses such as OFL-1.1 and the Ubuntu Font License. Preserve the required notices when distributing fonts.
- `encoding_rs`: includes BSD-3-Clause obligations.
- `assets/icons/*.svg`: Hugeicons Core Free Icons, MIT License. The notice is kept in `assets/icons/LICENSE.md`.
- `r-efi`: includes LGPL-2.1-or-later on relevant targets.

The generated [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and [`THIRD_PARTY_LICENSES.txt`](THIRD_PARTY_LICENSES.txt) provide the full package inventory and collected license texts. Re-run `python3 scripts/generate_notices.py` after dependency changes.

## License

BUTTno is released under the **MIT License**. See [LICENSE](LICENSE).

Copyright (c) 2026 legionsa.

The MIT license applies to the original BUTTno source code, the original app icon, and documentation. Third-party dependencies remain under their own licenses listed above.

## Open-source ethics and rights review

This section is an engineering ethics review, not legal advice.

| Check | Status | Notes |
| --- | --- | --- |
| Protocol interoperability | Pass with conditions | Icecast, Shoutcast, RTMP, MP3, AAC, Opus, Vorbis, FLAC, and WAV are technical standards or generic formats. |
| Affiliation disclosure | Pass | The README states that BUTTno is independent and not endorsed. |
| Visual identity | Pass | Original Golden Gate-inspired layout, original app icon, and Hugeicons under MIT. |
| Third-party design document | Excluded | `DESIGN (12).md` is a user-supplied reference and is ignored by Git. Do not redistribute it without permission. |
| Credential handling | Pass | Server passwords, bearer tokens, network token, application lock password and BUTTno Link password are encrypted at rest with ChaCha20-Poly1305 (`enc:v1:` values) using an owner-only `credentials.key` next to the configuration. Legacy plaintext configurations migrate on next save. Local prefill defaults live in gitignored `.local/prefill.json` and public packaging disables them with `BUTTNO_PUBLIC_BUILD=1`. |
| Project license | Pass | MIT, see `LICENSE`. |
| Dependency notices | Pass | Full package inventory, declared licenses, repositories, and collected license texts are generated from `Cargo.lock` and crate sources into `THIRD_PARTY_NOTICES.md` and `THIRD_PARTY_LICENSES.txt` by `scripts/generate_notices.py`. Key LGPL, MPL, and font obligations are summarized there. |
| Feature claims | Pass | Unsupported features are disclosed as not implemented. |
