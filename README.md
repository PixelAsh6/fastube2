# FasTUBE

A Spotify-like desktop music player for YouTube Music, built in Rust with GPUI.
Windows-first, MIT licensed, UI-free core crates.

![status](https://img.shields.io/badge/status-pre--release-orange)

## What works today (pre-release)

- Real YouTube Music: anonymous home feed, search, playlist/album pages; playback via the
  InnerTube + HLS fast path (no PO token needed) with a yt-dlp.exe run-time fallback
- Sign-in through a separate WebView2 window; the session cookie lives in Windows
  Credential Manager and requests are signed with SAPISIDHASH
- Library: signed-in carousels, liked songs, queue with reordering, lyrics (LRCLIB)
  with synced highlight and click-to-seek
- Fullscreen mode (F / Q / Esc), light and dark themes, art-derived accent colors
- Downloads: deduped per video id; downloaded playback always wins over streaming
- Spotify playlist import with a match engine and a doubtful-match review pass
- Group listening: LAN party control from a phone (embedded web page, QR, mDNS) and
  internet sessions over iroh, with a host-authoritative room state machine
- Integrations: Discord Rich Presence and Last.fm scrobbling (bring your own app keys)
- Tray icon with close-to-tray, global Shift+Down output quick-switch, SMTC media keys

## Building

- Rust stable (edition 2024), Visual Studio Build Tools with the C++ workload
- `cargo build --release` produces `fastube.exe` (UI) and `fastube-signin.exe`
  (the WebView2 sign-in helper); both must sit next to each other
- Local playback needs audio files passed at launch: `fastube --file <folder>`
- CI (GitHub Actions) is the canonical build: fmt, clippy `-D warnings`, tests, and a
  license check (cargo-deny) on every push

## Privacy and secrets

Session cookies go to Windows Credential Manager and are zeroized in memory; stream
URLs and cookies are redacted from logs and crash reports; yt-dlp.exe is downloaded at
run time with SHA-256 verification and is never bundled (GPLv3+ tool, unmodified use
as an external process).

## License

MIT. See [LICENSE](LICENSE). Third-party notices in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
