# FasTUBE

A Spotify-like Windows desktop music player streaming from YouTube Music, built in Rust with
GPUI. Local-first, dark and light, colors sampled from the album art, lyrics that sing along,
queue you can shape, downloads, devices and parties.

Windows-first. Unofficial client: it speaks YouTube Music's own web API, which can change under
it at any time.

## Status

Early development. Milestones and the full plan live in the repo handover notes (not committed).
The design system lives in `design/`.

## Build

Requires the stable Rust toolchain (MSVC) and Visual Studio Build Tools with the C++ workload.

```
cargo build --release
```

The first run downloads the stream engine tools into the data folder; nothing GPL is bundled
in the binary or the installer.

## License

MIT. See [LICENSE](LICENSE). Third-party font and icon licenses ship in the notices file with
releases.
