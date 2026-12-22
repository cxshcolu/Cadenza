<div align="center">

  <img src="native/assets/app-icons/cadenza-mark.svg" width="112" height="112" alt="Cadenza icon"/>

  <h1>Cadenza</h1>

  <p>A clean, fast music player with streaming &amp; local playback, on-demand music videos, real-time audio effects, and synced lyrics.</p>

  <p>
    <img src="https://img.shields.io/badge/license-GPL--3.0-f5a623?style=flat-square" alt="License: GPL-3.0"/>
    <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20wgpu-1b1f2a?style=flat-square" alt="Built with Rust and wgpu"/>
    <img src="https://img.shields.io/badge/status-active%20development-34d399?style=flat-square" alt="Status"/>
  </p>

</div>

---

## About

**Cadenza** is a native, GPU-accelerated music player focused on speed, clean design, and high-quality audio and video playback. Built with Rust and `wgpu`, it targets desktop (Windows, macOS, Linux) with plans for an Android version in the future.

---

## Features

- **Streaming & local playback** — YouTube Music search, personalized Home feed, playlists, albums, artists, autoplay radio, and local audio playback (FLAC, MP3, M4A, ALAC, WAV, OGG, Opus).
- **On-demand Music Video mode** — Switch seamlessly between audio-only and full-window widescreen music videos with hardware-accelerated H.264 decoding, dynamic quality selection (`480p` / `720p` / `1080p`), and customizable karaoke captions (`CC`).
- **Audio Lab (real-time DSP)** — 6-band parametric equalizer with 15 studio presets, stereo **Reverb**, **8D Audio**, **Peak Limiter**, live **16-band spectrum analyzer**, L/R peak meters, and **RMS dBFS loudness** readout.
- **Playback transitions** — Choose between **Gapless**, **Crossfade**, **Quick Mix**, **Smooth Fade**, and **Vinyl Cut**, with automatic loudness normalization and smart retry recovery.
- **Synced lyrics** — Word-by-word karaoke lyrics with adlibs, local `.lrc` and embedded tag support, per-song timing offset, romanization readings, and optional translation providers.
- **Listening Stats** — Built-in monthly recap view with listening time, play counts, top artists, and top tracks.
- **Integrations** — Built-in **Discord Rich Presence** (local IPC socket, no login required), **Last.fm** and **ListenBrainz** scrobbling with an offline queue, and native OS media controls (SMTC / MPRIS).
- **Studio Slate UI** — Guided first-user onboarding with taste preferences, animated seekbar, smooth page transitions, experimental **Liquid Glass** theme, and multi-profile listener support.

---

## Downloads

Prebuilt `.exe` releases will be posted on the GitHub Releases page once the first release is ready.

---

## Project Structure

- `core/` (`cadenza-core`) — Backend engine: streaming client, library & recap, local file scanner, lyrics providers/parser/translation, offline scrobble queue, Discord IPC, and profiles.
- `native/` (`cadenza-native`) — GPU-accelerated UI (`wgpu`, `winit`, `taffy`, `cosmic-text`), audio playback & DSP chain (`symphonia`, `cpal`, `eq`, `fx`, `meter`), hardware/software H.264 video pipeline, and Preferences/Stats UI.

---

## License

Cadenza is free, open-source software licensed under the **GNU General Public License v3.0**. See [LICENSE](LICENSE) and [NOTICE](NOTICE) for full license terms and third-party attributions.
