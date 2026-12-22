# System Architecture

Cadenza combines a native Rust desktop music player (`core/` + `native/`) with an offline reproducible recommendation pipeline (`data/` + `experiments/` + `tests/`).

## High-Level Data & Recommendation Flow

```mermaid
flowchart LR
    LB["ListenBrainz Dump / Sample CSV"] --> Prep["data/scripts/prepare_listenbrainz.py\n(Sessionize, Skip Label, Chronological Split)"]
    Prep --> Exp["experiments/td_sa_dr.py\n(Baselines & TD-SA-DR Evaluation)"]
    Exp --> Metrics["Hit@K · NDCG@K · MRR@K · ILD · Coverage"]

    User["Desktop Listener (Cadenza Native)"] --> LocalDB["Local Library & Listening History\n(core/src/library/)"]
    LocalDB --> Engine["Local Recommender\n(core/src/recommender/)"]
    Engine --> UI["Home Feed & Autoplay Queue\n(native/src/pages/home.rs)"]
```

## Components

1. **Data Pipeline (`data/`):**
   - `data/sample/`: 50-row anonymized CC0 schema sample for instant local verification and CI unit tests.
   - `data/scripts/`: Reproducible preprocessing script that filters invalid records, derives `completion_ratio` and `skipped`, assigns 30-minute sessions, and outputs leak-free chronological train/val/test splits.
2. **Offline Modeling (`experiments/`):**
   - Implements Popularity, Item-KNN, and Recency-Only baselines alongside the **TD-SA-DR** (Time-Decay, Skip-Aware, Diversity-Re-ranked) recommender.
   - Computes ranking accuracy (`Hit@10`, `NDCG@10`, `MRR@10`) and beyond-accuracy diversity metrics (Intra-List Diversity and Artist Coverage).
3. **Native Desktop Prototype (`core/` and `native/`):**
   - Local-first Rust audio/video player with GPU-accelerated `wgpu` rendering, real-time listening-duration checkpointing, and on-device recommendation rows.
4. **Verification (`tests/`):**
   - Automated unit tests validating exponential time-decay monotonicity, skip-filter thresholds, strict chronological splitting (no future leakage), and diversity re-ranking constraints.
