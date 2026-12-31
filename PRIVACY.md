# Privacy policy

BUTTno is a local desktop audio broadcasting application. It does not include analytics, telemetry, advertising, or crash reporting that sends data to the project.

## Data stored on your computer

- Settings are stored locally in the `BUTTno` configuration directory (`~/Library/Application Support/BUTTno/config.json` on macOS, `%APPDATA%\BUTTno\config.json` on Windows).
- Server passwords, bearer tokens, control-server token, lock password, and BUTTno Link password are encrypted at rest with ChaCha20-Poly1305 using a local `credentials.key`.
- Recordings are stored in the folder you select (default `Music/BUTTno recordings`).
- Update downloads are saved to `Downloads/BUTTno Updates`.

## Network connections

BUTTno connects to the network only for functions you configure or request:

- Streaming servers you add (Icecast, Shoutcast, WebRTC/WHIP) and their listener statistics URLs.
- The update manifest at `https://raw.githubusercontent.com/legionsa/BUTTno/main/updates.json` when checking for or downloading updates, unless update checks are disabled in Settings.
- Song metadata sources you enable (a URL, a local file, or Music/Spotify/Vox player metadata on macOS).
- The local command server listens on `127.0.0.1:1257` by default. Remote access is off unless you enable **Allow remote hosts** (`-A`).
- MIDI input is read locally from your configured MIDI device.

No information is sent to the BUTTno project by these features. Third-party services you configure have their own privacy policies.

Contact: open an issue at https://github.com/legionsa/BUTTno/issues.
