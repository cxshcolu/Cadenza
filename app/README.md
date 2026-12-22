# Cadenza Native Desktop Prototype

The native Rust desktop application lives in the Cargo workspace at the repository root:

- [`../core/`](../core/) — Shared Rust core crate (`cadenza-core`): local library & listening-history persistence, YouTube Music InnerTube client, recommendation engine, lyrics providers, Discord Rich Presence, and auto-updater.
- [`../native/`](../native/) — Native GPU-accelerated (`wgpu`) desktop UI (`cadenza-native`), audio/video playback, onboarding taste modeling, and Home recommendation feed.

Run the prototype from the repository root:

```bash
cargo run
```
