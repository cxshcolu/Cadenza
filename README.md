<div align="center">

  <img src="native/assets/app-icons/cadenza-mark.svg" width="112" height="112" alt="Cadenza icon"/>

  <h1>Cadenza</h1>

  <p>A native, GPU-accelerated desktop music player with streaming &amp; local playback, on-demand music videos, real-time Audio Lab DSP, synced karaoke lyrics, and custom wallpapers.</p>

  <p>
    <img src="https://img.shields.io/badge/license-GPL--3.0-f5a623?style=flat-square" alt="License: GPL-3.0"/>
    <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20wgpu-1b1f2a?style=flat-square" alt="Built with Rust and wgpu"/>
    <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-34d399?style=flat-square" alt="Platforms"/>
  </p>

</div>

---

## About

**Cadenza** is a fast, pure-Rust desktop music player built on `wgpu` and custom native UI. It combines lossless local playback, online streaming, hardware-accelerated music videos, real-time audio effects, and a Studio Slate + Liquid Glass interface into a lightweight native binary.

---

## Features

- **Streaming & Local Playback** — Search, personalized Home recommendations, Daily Mixes, playlists with Backdrop artwork, autoplay radio, on-device audio disk caching, and in-place local audio playback (`FLAC`, `MP3`, `M4A`, `ALAC`, `WAV`, `OGG`, `Opus`).
- **On-Demand Music Video Mode** — Switch seamlessly between studio audio and full-window music videos with hardware-accelerated decoding, quality selection (`480p` / `720p` / `1080p`), SponsorBlock intro sync, and customizable karaoke captions (`CC`).
- **Audio Lab & Speed / Vibe** — 6-band parametric equalizer with AutoEq headphone profiles, **Slowed**, **Slowed + Reverb**, **Nightcore**, **Daycore**, custom playback speed, stereo **Reverb**, **8D Audio**, **Peak Limiter**, and a real-time audio visualizer.
- **Synced Karaoke Lyrics** — Word-by-word lyrics, local `.lrc` and embedded tag support, per-song timing offset, Japanese/Chinese/Korean romanization & Hangul readings, and optional lyrics translation.
- **Customisation & Liquid Glass** — Custom workspace wallpapers (`PNG`, `JPG`, `WebP`, animated `GIF`, and looping `.mp4` up to 30s) with live opacity & blur controls, accent color themes, ambient particles, and frosted **Liquid Glass** surfaces.
- **Spotify Playlist Import** — Paste any public Spotify playlist, album, or track link (including cover art) or import private playlists & Liked Songs from **Exportify** (`.csv`) and Spotify JSON exports.
- **Accounts, Bindings & Integrations** — Bind Discord and/or Google to a single Cadenza ID with cloud playlist & likes sync, built-in **Discord Rich Presence** (local IPC, no login required), **Last.fm** & **ListenBrainz** scrobbling, native OS media controls (SMTC / MPRIS), and automatic GitHub Releases updates.
- **Listening Statistics** — Dedicated Statistics view with play counts, listening time, top artists, and top tracks.

---

## Downloads

Prebuilt installers and binaries are available on the [GitHub Releases](https://github.com/cxshcolu/Cadenza/releases) page.

---

## Building from Source

### Prerequisites
- [Rust](https://rustup.rs/) (stable toolchain)

### Optional Local Configuration
Cadenza builds and runs out of the box with no credentials required. To enable optional OAuth sign-in or cloud sync in your own local build, copy `.cargo/config.toml.example` to `.cargo/config.toml` (gitignored) and fill in your own values:

```bash
cp .cargo/config.toml.example .cargo/config.toml
cargo run --release
```

---

## Project Structure

- `core/` (`cadenza-core`) — Streaming client, SQLite library & recommendation engine, local file scanner, lyrics providers/parser/translation, Spotify importer, Discord IPC, scrobbling, and GitHub auto-updater.
- `native/` (`cadenza-native`) — GPU-accelerated UI (`wgpu`, `winit`, `taffy`, `cosmic-text`), audio playback & DSP chain (`symphonia`, `cpal`, `rubato`), Media Foundation video & wallpaper decoding, and desktop shell.

---

## License

Cadenza is free, open-source software licensed under the **GNU General Public License v3.0**. See [LICENSE](LICENSE) and [NOTICE](NOTICE) for full license terms and third-party attributions.
