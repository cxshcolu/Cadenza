# SE2 Week 1 Project Package

**Course:** Software Engineering 2 (BS Computer Science – Specialization in Data Science)  
**Institution:** Laguna University – College of Computing Studies  
**Academic Year:** 2026–2027, Second Semester  
**Group Number:** `[Group XX]`  
**Section:** `[BSCS-DS Section]`  
**Members:**  
- Member 1 (Software Engineering Lead): `[Full Name]` (`[Student Number]`)  
- Member 2 (Data Science Lead): `[Full Name]` (`[Student Number]`)  

**Submission Date:** December 23, 2026  
**Repository URL:** `[https://github.com/<owner>/<repo>]` (Tag/Commit: `[week01-submission / <commit-hash>]`)  
**Google Docs Proposal Link (Editor Access Granted):** `[Insert Google Docs URL]`  
**Dataset Source URL:** `https://data.metabrainz.org/pub/musicbrainz/listenbrainz/`  

---

# W1-A. Concept Proposal

## 1. Title
**Cadenza: A Data-Driven Desktop Music System for Personalized Recommendation and Preference Modeling of Everyday Listeners**

## 2. Background and Research Gap

Most people today listen to music through large streaming platforms such as Spotify, Apple Music, or YouTube Music. Behind the scenes, these services rely on cloud-hosted recommendation engines that track every click, play, search, and playlist edit across millions of accounts. While those systems are convenient, everyday desktop listeners still run into practical problems. First, recommendations are treated as a black box stored on third-party servers; listeners have little visibility into how their taste profile is built and almost no control over their own listening data. Second, people who combine streamed tracks with local audio libraries (such as FLAC or MP3 collections) rarely get unified preference modeling across both sources. Third, many existing desktop music clients either rely on heavy web-wrapper frameworks (like Electron) that consume excessive memory, or they act purely as playback utilities with no analytical recommendation layer at all.

From a Computer Science and Data Science standpoint, music recommendation for everyday listeners is not just a matter of counting play totals. Listening behavior is made up of **implicit feedback**—play counts, partial listens, early skips, likes, and time-of-day or recency patterns—rather than explicit 1-to-5 star ratings (Hu, Koren, & Volinsky, 2008). Listeners' tastes also shift over time: a track played heavily three months ago is usually a weaker signal of current mood than tracks played this week (Koren, 2009). At the same time, purely collaborative models suffer from cold-start issues for new or niche tracks, while simple rule-based heuristics (such as ranking songs only by recent play counts or pulling generic "related tracks" lists) fail to capture latent similarities across artists and genres (Schedl, Zamani, Chen, Deldjoo, & Elahi, 2018).

In Cadenza's current desktop prototype (`cadenza-core`), the home feed uses a lightweight heuristic model (`Taste`) that applies an exponential time decay to plays over a 14-day half-life constant, adds a fixed bonus for liked songs, filters out skipped tracks and repeatedly skipped artists, and selects recommendation seeds via Efraimidis-Spirakis weighted sampling. Although this rule-based approach works out of the box without training data, it has clear limitations:
1. It treats each song and artist independently and cannot learn latent user-item preference factors from broader listening patterns.
2. It relies on fixed, hand-tuned weights (decay constant = 14 days, like bonus = +1.5, artist skip threshold = 3) without empirical validation against real listening logs.
3. It does not quantify recommendation quality (such as ranking precision, recall, or diversity) against established collaborative or hybrid baselines.

This creates a focused research and engineering gap: **how can a lightweight, local-first desktop music system model everyday listener preferences using implicit temporal feedback and hybrid collaborative-content methods, while remaining computationally feasible on consumer hardware and outperforming simple heuristic baselines?**

## 3. Research Question and Specific Questions

**Main Research Question:**  
How can implicit listening signals (plays, listen duration, recency, likes, and early skips) be modeled in a hybrid recommendation pipeline to improve personalized next-track and home-feed recommendations in a local-first desktop music application compared to a recency-weighted heuristic baseline?

**Specific Research Questions:**
1. How do different implicit feedback formulations (binary plays vs. time-decayed play frequency with skip penalties) affect user preference representation on real-world listening logs?
2. To what extent does an implicit collaborative filtering model (Implicit Alternating Least Squares, iALS) or a hybrid collaborative-content model outperform Cadenza's existing recency-weighted heuristic baseline on standard Top-$K$ ranking metrics?
3. What trade-offs exist between recommendation accuracy, catalog diversity/novelty, and local inference latency when deploying preference scoring inside a native desktop music player?

## 4. Computer Science Foundation

The project is grounded in core Computer Science and Data Science areas aligned with CHED CMO No. 25, s. 2015 and the ACM/IEEE-CS/AAAI CS2023 curriculum (specifically Algorithms and Complexity, Artificial Intelligence / Machine Learning, Data Management, and Software Engineering):

- **Inputs:**
  - *Public Benchmark Data (Offline Training & Evaluation):* Timestamped listening events $(u, i, t, d)$ consisting of anonymized user identifier $u$, track/recording identifier $i$, UTC timestamp $t$, and track metadata (artist, release, duration, tags/genres) from the ListenBrainz public dataset.
  - *Local Application Telemetry (Online Inference in Cadenza):* Local `PlayEvent` records (`song_id`, `played_at`, `play_time`), `LibrarySong` states (`liked_at`, `play_count`, `listened_ms`), and `Skip` records (`song_id`, `artists`, `at`) stored per profile on the user's machine.
- **Outputs:**
  - Ranked Top-$K$ track/artist recommendation lists for home-feed shelves (e.g., *Because You Like*, *More Like*, genre discovery) and seed-selection weights.
  - Explainable preference summary statistics (top genres, recent listening shifts, and taste profile vectors) surfaced in Cadenza's Stats/Home views.
- **Core Algorithmic Foundations:**
  - Sparse user-item interaction matrices and weighted matrix factorization for implicit feedback (Hu et al., 2008).
  - Temporal decay weighting $w(t) = \exp(-\Delta t / \tau)$ to model preference drift (Koren, 2009).
  - Content similarity using TF-IDF / cosine similarity over artist and genre/tag metadata to mitigate item cold-start.
  - Probabilistic weighted reservoir sampling (Efraimidis & Spirakis, 2006) to balance exploitation (familiar taste) and exploration (fresh discovery).
- **Assumptions:**
  - Repeated plays and longer listen durations indicate stronger positive preference, whereas early skips indicate negative or neutral preference.
  - A user's recent listening window (e.g., 30 to 90 days) is more predictive of near-term listening than older historical plays.
  - Public scrobble logs from ListenBrainz exhibit realistic everyday listening distributions (heavy-tailed artist popularity, repeat listening, session bursts) suitable for evaluating preference models before local integration.

## 5. General and Specific Objectives

**General Objective:**  
To design, evaluate, and integrate a data-driven preference modeling and personalized recommendation module into Cadenza, a native desktop music system, using implicit listening signals and reproducible offline evaluation.

**Specific Objectives:**
1. Acquire, inspect, and preprocess an authorized subset of the ListenBrainz public listening dataset into a clean, documented schema compatible with Cadenza's local listening records.
2. Formalize Cadenza's existing recency-weighted heuristic (`Taste`) alongside a non-personalized popularity baseline so both can be benchmarked fairly on identical train/test splits.
3. Implement and tune at least two data-driven alternative models—(a) Time-Decayed Implicit Matrix Factorization (iALS) and (b) a Hybrid Implicit + Metadata (Artist/Genre) Recommender—incorporating negative or down-weighted skip/short-listen signals where available.
4. Evaluate all candidate models using a temporal holdout protocol on Top-$K$ ranking accuracy (`NDCG@10`, `Recall@10`, `MAP@10`), beyond-accuracy metrics (intra-list diversity, catalog coverage), and runtime/memory overhead.
5. Package the best-performing model's scoring logic or precomputed lightweight artifacts into Cadenza's Rust backend (`cadenza-core`) so everyday desktop users receive personalized, privacy-preserving recommendations with low latency.

## 6. Scope and Limitations

**Scope:**
- **Primary Analytical Capability:** Personalized Top-$K$ music recommendation and implicit preference modeling.
- **Data Scope:** A manageable, reproducible subset of ListenBrainz public listening dumps (targeted at ~200,000–500,000 listening events across active users after filtering sparse accounts and tracks) for offline experimentation, plus local per-profile listening logs inside Cadenza for desktop integration.
- **Application Scope:** Integration of the selected preference scoring and recommendation logic into Cadenza's desktop client (`cadenza-core` and `cadenza-native` on Windows), focused on the Home recommendation feed and Listening Stats views.

**Limitations:**
- The project does **not** perform raw audio waveform deep learning (e.g., CNNs over spectrograms), as audio feature extraction at scale exceeds two-student compute and time budgets. Metadata (artist, genre/tags, release) and interaction logs are used instead.
- Week 1 covers concept formulation, dataset verification, technology assessment, and engineering controls; actual model training and experimental results will be executed in subsequent weeks.
- Because public scrobble dumps (like ListenBrainz) primarily record completed listens rather than explicit mid-song skip buttons, skip-penalty behavior will be evaluated either via short-play duration proxies where available or via local Cadenza telemetry tests, and this distinction will be clearly documented.
- Mobile builds (Android/iOS) and cloud-hosted multi-user servers are outside the scope of this semester's SE2 deliverable.

## 7. Significance and Intended Users

**Intended Users:**
- **Everyday Desktop Music Listeners:** Students, developers, and office workers who listen to music daily on desktop machines (mixing streamed tracks and local audio files) and want relevant, non-repetitive recommendations without giving up control of their listening history.
- **Privacy-Conscious Music Enthusiasts:** Listeners who prefer local-first software that keeps preference profiles on their own computer rather than locking them inside proprietary cloud ecosystems.
- **CS / Data Science Students and Open-Source Maintainers:** Developers studying how offline Python-evaluated recommender models can be translated into clean, low-overhead native desktop software.

**Significance:**  
This work bridges the gap between academic recommender system evaluation and real desktop software engineering. Instead of leaving a model inside an isolated notebook, the team embeds verified preference modeling directly into a fast, open-source Rust desktop application while maintaining strict reproducibility and privacy.

## 8. Related Methods

Music recommendation research generally falls into four families:
1. **Heuristic and Temporal Recency Models:** Score tracks using play counts, recency decay, and rule-based filtering. These are fast and easy to run locally (as in Cadenza's current `Taste` module) but cannot generalize beyond items a user has already interacted with.
2. **Neighborhood-Based Collaborative Filtering (Item-kNN):** Computes cosine or BM25 similarity between tracks based on co-listening patterns across users. It is interpretable and competitive on sparse datasets, though raw item-item similarity matrices can grow large without top-$N$ pruning (Ning & Karypis, 2011).
3. **Latent Factor Models for Implicit Feedback (iALS / BPR):** Factorizes the user-item interaction matrix into low-dimensional embeddings. Hu et al. (2008) introduced confidence-weighted Alternating Least Squares (iALS) for implicit data, while Rendle et al. (2009) proposed Bayesian Personalized Ranking (BPR) to directly optimize pairwise ranking.
4. **Hybrid Content + Collaborative Models:** Combines interaction factors with side information such as artist identity, genre tags, or release metadata to handle cold-start items and improve genre diversity (Schedl et al., 2018).

## 9. Methodology and Evaluation Plan

### 9.1 Development and Modeling Workflow
1. **Data Acquisition & Cleaning:** Download an authorized ListenBrainz incremental/public dump, parse JSON-lines listening events, deduplicate timestamps, normalize artist/track identifiers, and filter ultra-sparse users/items (e.g., users with $\ge 10$ listens and tracks with $\ge 5$ listens) to ensure a stable evaluation matrix.
2. **Feature & Signal Engineering:** Compute user-track interaction weights using (a) raw counts, (b) log-scaled confidence $c_{ui} = 1 + \alpha \log(1 + r_{ui}/\epsilon)$, and (c) exponential time decay $w(t) = \exp(-\Delta t / \tau)$ with tunable half-life $\tau \in \{7, 14, 30\}$ days.
3. **Model Implementation:** Implement and compare:
   - **Baseline A (Most-Popular / Recency):** Non-personalized popularity ranking.
   - **Baseline B (Cadenza Current Heuristic):** Local exponential time-decay + artist/genre seed ranking (mirroring `core/src/recommend/mod.rs`).
   - **Alternative 1 (Time-Decayed iALS):** Implicit matrix factorization using confidence weights derived from time-decayed play counts.
   - **Alternative 2 (Hybrid Item-kNN / iALS + Metadata):** Blends collaborative scores with artist/genre similarity and diversity re-ranking.
4. **Desktop Integration:** Export the winning scoring formulation (and/or compact item-similarity or preference-weight logic) into `cadenza-core/src/recommend/`, keeping inference under 50 ms on a standard laptop CPU.

### 9.2 Evaluation Protocol
- **Data Splitting:** Strict **temporal split** (e.g., first 80% of each user's chronological listening history for training, next 10% for validation/hyperparameter tuning, final 10% for testing). A temporal split prevents data leakage that occurs with random splits in time-ordered listening logs (Schedl et al., 2018).
- **Candidate Metrics:**
  - *Ranking Accuracy:* `NDCG@10` (primary metric), `Recall@10`, `Precision@10`, and `MAP@10`.
  - *Beyond-Accuracy Quality:* Intra-List Diversity (based on artist/genre spread), Catalog Coverage (% of unique tracks recommended), and Novelty (mean inverse item popularity).
  - *Systems Efficiency:* Training time, memory footprint (MB), and per-user recommendation latency (ms).
- **Reproducibility:** Fixed random seeds, version-controlled preprocessing scripts in the team's Git repository, and documented dataset snapshot dates. *(Note: No experimental results are reported in Week 1; baseline and model experiments begin in Week 2.)*

## 10. Expected Technical Contribution

1. **Empirical Validation of Implicit Preference Modeling:** A reproducible benchmark comparing Cadenza's hand-tuned recency heuristic against time-decayed implicit collaborative and hybrid models on real public listening data.
2. **Lightweight Local-First Recommendation Engine:** A clean architectural pattern for translating offline-validated Data Science models into a native Rust desktop application (`cadenza-core`) with zero cloud lock-in and low resource usage.
3. **Unified Taste & Telemetry Schema:** A documented local data schema that bridges public scrobble standards (ListenBrainz) with desktop playback signals (play duration, likes, and early skips).

## 11. References

- ACM, IEEE Computer Society, & AAAI. (2023). *Computer Science Curricula 2023 (CS2023)*. https://csed.acm.org/
- Commission on Higher Education (CHED). (2015). *CHED Memorandum Order (CMO) No. 25, s. 2015: Revised Policies, Standards and Guidelines for BSCS, BSIS, and BSIT Programs*.
- Efraimidis, P. S., & Spirakis, P. G. (2006). Weighted random sampling with a reservoir. *Information Processing Letters*, 97(5), 181–185. https://doi.org/10.1016/j.ipl.2005.11.003
- Fucio, C. L., & Banocnoc, J. A. (2024). *Software Engineering 2, Prelim Modules (v2.01182024): Module 1 – Software Reuse, Frameworks, and Product Lines*. Laguna University.
- Hu, Y., Koren, Y., & Volinsky, C. (2008). Collaborative filtering for implicit feedback datasets. *Proceedings of the 8th IEEE International Conference on Data Mining (ICDM)*, 263–272. https://doi.org/10.1109/ICDM.2008.22
- Koren, Y. (2009). Collaborative filtering with temporal dynamics. *Proceedings of the 15th ACM SIGKDD International Conference on Knowledge Discovery and Data Mining*, 447–456. https://doi.org/10.1145/1557019.1557072
- MetaBrainz Foundation. (2026). *ListenBrainz Public Data Dumps*. https://data.metabrainz.org/pub/musicbrainz/listenbrainz/
- Ning, X., & Karypis, G. (2011). SLIM: Sparse linear methods for top-N recommender systems. *Proceedings of the 11th IEEE International Conference on Data Mining (ICDM)*, 497–506.
- Rendle, S., Freudenthaler, C., Gantner, Z., & Schmidt-Thieme, L. (2009). BPR: Bayesian personalized ranking from implicit feedback. *Proceedings of the 25th Conference on Uncertainty in Artificial Intelligence (UAI)*, 452–461.
- Schedl, M., Zamani, H., Chen, C.-W., Deldjoo, Y., & Elahi, M. (2018). Current challenges and visions in music recommender systems research. *International Journal of Multimedia Information Retrieval*, 7(2), 95–116. https://doi.org/10.1007/s13735-018-0154-2

---

# W1-B. Dataset Feasibility Pack

## 1. Dataset Source, Provenance, and License

- **Dataset Name:** ListenBrainz Public Listening Data Dumps (Incremental / Monthly Export Subset)
- **Owner / Publisher:** MetaBrainz Foundation (open music encyclopedia & scrobbling project)
- **Source URL:** `https://data.metabrainz.org/pub/musicbrainz/listenbrainz/` (Documentation: `https://listenbrainz.readthedocs.io/en/latest/users/dumps.html`)
- **Access Date Verified:** `[December 22, 2026]`
- **License:** **CC0 1.0 Universal (Public Domain Dedication)** for the public listening dump data. This permits unrestricted academic analysis, transformation, and reproduction without proprietary API scraping or copyright violations.
- **Why This Dataset Fits Cadenza:** Cadenza already includes a built-in ListenBrainz scrobbler (`core/src/integrations/scrobble.rs`), and ListenBrainz's event schema (user, timestamp, track, artist, duration, release) aligns closely with Cadenza's local `PlayEvent` and `SongItem` structures.

### Reproducible Retrieval Procedure
1. Navigate to `https://data.metabrainz.org/pub/musicbrainz/listenbrainz/incremental/` and download one recent incremental dump archive (`.tar.zst` or `.tar.xz`, typically 50–250 MB compressed).
2. Decompress locally using `zstd` / `tar` into `data/raw/` (excluded from Git via `.gitignore` so large raw dumps are not committed).
3. Run the team's deterministic sampling script (`scripts/sample_listenbrainz.py`) to extract a manageable working slice (e.g., 200,000–500,000 listen events across users with $\ge 10$ listens) into Parquet/CSV format for Week 2 exploratory data analysis.
4. *(Permitted Sample Evidence)* Include a 50-row anonymized preview CSV (`data/sample_listenbrainz_50.csv`) in the repository for instructor inspection.

## 2. Data Dictionary and Profile

ListenBrainz dumps are stored as newline-delimited JSON (`.jsonl`) records. The key fields extracted for Cadenza's preference modeling pipeline are summarized below:

| Field Name | Data Type | Source Path / Origin | Description | Expected Missingness / Notes |
| :--- | :--- | :--- | :--- | :--- |
| `user_id` | Integer / String | `user_id` (hashed locally) | Pseudonymous listener ID in ListenBrainz | 0% missing; hashed locally before modeling |
| `listened_at` | Integer (Unix Epoch s) | `listened_at` | UTC timestamp when playback was logged | 0% missing; used for temporal decay & splits |
| `recording_msid` | UUID String | `recording_msid` | Unique MessyBrainz/recording identifier | <1% missing; fallback to normalized artist+track |
| `recording_mbid` | UUID String (Nullable) | `track_metadata.mbid_mapping.recording_mbid` | Canonical MusicBrainz recording ID | ~15–25% missing on unmapped indie/local tracks |
| `artist_name` | String | `track_metadata.artist_name` | Primary artist credit string | <0.5% missing; normalized (lowercase/trimmed) |
| `track_name` | String | `track_metadata.track_name` | Track title | <0.5% missing |
| `release_name` | String (Nullable) | `track_metadata.release_name` | Album or single title | ~5–15% missing |
| `duration_ms` | Integer (Nullable) | `track_metadata.additional_info.duration_ms` | Track length in milliseconds | ~10–20% missing depending on scrobble client |
| `tags / genres` | List\<String\> | Joined via MusicBrainz / iTunes genre map | Genre/style labels for content similarity | Sparse on niche tracks; handled via fallback family map |

**Target Working Dataset Profile (Planned Slice):**
- **Estimated Raw Slice Size:** ~150 MB compressed (~600 MB uncompressed JSONL)
- **Filtered Modeling Subset:** ~250,000–500,000 listen events, ~3,000–8,000 active users, ~30,000–60,000 unique tracks
- **Expected Sparsity:** >99.5% user-item matrix sparsity (typical for music listening datasets, justifying sparse CSR matrices and implicit factorization)

### Companion Local Schema (Cadenza Application)
In Cadenza's local storage (`core/src/library/mod.rs`), user interactions are stored on-device with `PlayEvent(song_id, played_at, play_time)`, `LibrarySong(id, liked_at, last_played_at, play_count, listened_ms)`, and `Skip(song_id, artists, at)`.

## 3. Ethics, Privacy, and Bias Assessment

- **Personal Data and Consent:** ListenBrainz users explicitly opt into public scrobbling under MetaBrainz's terms, and the dumps are released under CC0. Even so, usernames can be personally identifiable across platforms; therefore, our preprocessing pipeline immediately replaces raw usernames with salted local integer IDs and drops any free-text client metadata.
- **Compliance with Philippine Data Privacy Act (RA 10173):** No private personal information (names, emails, IP addresses, or private listening histories of non-consenting individuals) is collected. Within Cadenza itself, listening history stays strictly local on the user's machine unless the user manually enables an external scrobbler.
- **Potential Dataset Biases:**
  - *Platform / Demographic Bias:* ListenBrainz users skew toward tech-savvy, desktop/Linux/open-source music enthusiasts and may over-represent genres like rock, electronic, metal, or indie compared to mainstream pop listeners in the Philippines.
  - *Popularity Bias:* Head artists receive disproportionately more plays, which can cause standard collaborative filtering to over-recommend mainstream tracks. We will monitor this using Catalog Coverage and Novelty metrics.
  - *Implicit Signal Noise:* Automated background plays or left-on-repeat loops can inflate play counts; we will cap extreme per-day repeat counts per user-track pair during preprocessing.

## 4. Compute Resources

All data processing, model training, and desktop builds are sized to run comfortably on the team's personal student laptops without requiring paid cloud GPUs:

| Resource | Available Hardware (Team Laptops) | Planned Usage |
| :--- | :--- | :--- |
| **CPU** | 4–8 core x86_64 (`[e.g., Intel i5 / Ryzen 5]`) | Sparse matrix ops (`scipy`/`implicit` OpenMP), Rust `cargo build` |
| **RAM** | 8–16 GB | Processing 250k–500k events in Polars/Pandas (<2 GB peak RAM) |
| **GPU** | Integrated / Consumer DX12-capable GPU | Cadenza native `wgpu` UI rendering (not required for iALS training) |
| **Storage** | 10+ GB free SSD space | Raw dump (~600 MB), processed Parquet (<100 MB), Rust build cache (~3 GB) |
| **Fallback** | Google Colab (Free Tier) | Optional backup if hyperparameter grid search takes >15 minutes locally |

---

# W1-C. Reuse and Technology Assessment

## 1. Existing Approaches Reviewed

| Approach / System | How It Works | Strengths | Limitations for Our Goal |
| :--- | :--- | :--- | :--- |
| **Commercial Streaming Apps** (Spotify, YouTube Music) | Cloud-hosted deep/hybrid recommenders trained on global user graphs | High accuracy; huge catalog | Proprietary black box; requires cloud account; no local-file unified modeling |
| **Open-Source Electron Players** (Nuclear, Cider, Spotube) | Web UI wrapped in Chromium + third-party streaming APIs | Fast UI prototyping; cross-platform | High RAM footprint (300–600+ MB idle); mostly relay upstream API feeds rather than local preference modeling |
| **Standalone Academic Notebooks** (RecBole, Surprise demos) | Offline Python scripts evaluating CF models on static datasets | Strong experimental rigor | Not connected to a real music player; no real-time local user feedback loop |
| **Cadenza (Current Prototype)** | Native Rust + `wgpu` desktop player with rule-based `Taste` decay heuristic | Low memory, fast native UI, local-first storage, built-in scrobbling | Current recommender uses unvalidated fixed heuristics without collaborative/hybrid learning |

## 2. Baseline and Alternative Candidates to Compare

1. **Baseline 1 – Popularity / Recency Baseline:** Ranks tracks by global play count over the recent training window. Serves as a sanity-check floor.
2. **Baseline 2 – Cadenza Heuristic (`Taste`):** Replicates Cadenza's existing `exp(-age_days / 14.0)` temporal decay scoring + artist/genre affinity without latent factors.
3. **Alternative 1 – Time-Decayed Implicit ALS (iALS):** Weighted matrix factorization for implicit feedback (Hu et al., 2008) using time-decayed play counts as confidence weights.
4. **Alternative 2 – Hybrid Implicit + Metadata Model:** Combines iALS (or pruned Item-kNN) scores with artist/genre TF-IDF cosine similarity and diversity-aware re-ranking to improve cold-start handling and artist spread.

## 3. Library and Framework Options Compared

### A. Desktop Application Framework (Already Established in Cadenza)
| Option | Fit | License | Maintenance | Cost | Decision |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Rust + `wgpu` + `cadenza-core`** | Native speed, low RAM, full audio DSP (`symphonia`, `cpal`), already built | GPL-3.0 (app); MIT/Apache-2.0 crates | Active Rust ecosystem | Free | **Selected (Reused)** |
| **Electron (JS/TS)** | Easy web UI, mature ecosystem | MIT | Very active | Free | Rejected (high memory overhead, rewrite required) |
| **Tauri (Rust + WebView)** | Lighter than Electron, Rust backend | MIT / Apache-2.0 | Active | Free | Rejected (Cadenza's native `wgpu` UI is already implemented) |

### B. Data Science & Recommendation Libraries (Offline Training & Evaluation)
| Option | Fit | License | Maintenance | Cost | Learning Effort | Decision |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Python `implicit` + `scikit-learn` + `scipy`** | Purpose-built fast Cython/OpenMP iALS, BPR, and BM25/Cosine Item-kNN; sparse CSR support | MIT / BSD-3 | Mature, widely used | Free | Low–Moderate | **Selected** |
| **Python `Polars` / `Pandas`** | Fast parsing of large JSONL ListenBrainz dumps (`Polars` handles streaming well) | MIT / BSD-3 | Very active | Free | Low | **Selected** |
| **`Surprise` (scikit-surprise)** | Classic explicit-rating CF library | BSD-3 | Low activity | Free | Low | Rejected (designed for explicit 1–5 ratings, not implicit plays) |
| **`RecBole` (PyTorch)** | Comprehensive deep recsys benchmark suite | MIT | Active | Free | High | Rejected (heavy PyTorch/GPU overhead for scope) |
| **Pure Rust `linfa` / `ndarray`** | Zero Python bridge needed | MIT / Apache-2.0 | Moderate | Free | High | Deferred for offline training; Rust used for **lightweight inference** in `cadenza-core` |

## 4. Software Reuse Plan (Module 1 Alignment)

Following SE2 Module 1 principles on systematic software reuse, we clearly separate what is reused as-is, adapted, and built from scratch:

| Component | Category | Details & Rationale |
| :--- | :--- | :--- |
| **Cadenza Native UI & Audio Pipeline** (`native/`, `wgpu`, `symphonia`, `cpal`, `taffy`) | **Reused (As-Is)** | Existing GPU-accelerated desktop player and DSP engine; no need to rebuild playback infrastructure. |
| **Cadenza Core Networking & Storage** (`core/src/youtube`, `core/src/local`, `rusqlite`, `serde`) | **Reused (As-Is)** | Handles YouTube Music InnerTube metadata, local file scanning, and profile persistence. |
| **Python DS Stack** (`implicit`, `scikit-learn`, `scipy`, `polars`) | **Reused (Library)** | Standard open-source libraries for sparse matrix factorization, TF-IDF, and metric computation. |
| **Cadenza `Taste` & `Recommender` Module** (`core/src/recommend/mod.rs`, `genres.rs`) | **Adapted** | Refactored to support configurable decay constants, skip penalties, and hybrid scoring weights validated by our experiments. |
| **ListenBrainz ETL & Evaluation Harness** (`ml/` Python pipeline) | **Built (New)** | Custom scripts for ListenBrainz dump sampling, temporal splitting, baseline vs. iALS/hybrid benchmarking, and exporting compact weights/configs. |
| **Local Preference Model & Explanation View** | **Built (New)** | Lightweight Rust scoring integration and Stats/Home UI indicators showing why shelves/tracks were recommended. |

---

# W1-D. Project Control Artifacts

## 1. Repository Link and README
- **Repository URL:** `[https://github.com/<owner>/<repo>]` (Instructor invited as collaborator: `[Pending / Done]`)
- **Week 1 Commit / Tag:** `[week01-submission]`
- **README Status:** Existing root `README.md` documents Cadenza's features, project structure (`core/` and `native/`), and GPL-3.0 license. In Week 1, we will add an SE2 Data Science section pointing to `docs/` (proposal artifacts) and `ml/` (data feasibility & modeling scripts).

## 2. Roles and Task Allocation

Both members share ownership of code, analysis, testing, and documentation, with primary leads and mandatory cross-reviews:

| Member | Primary Role | Core Responsibilities | Cross-Review Duties |
| :--- | :--- | :--- | :--- |
| **Member 1: `[Full Name]`** | **Software Engineering Lead** | Git repository & CI/branch hygiene; `cadenza-core` recommendation module refactoring; local telemetry/schema integration; desktop UI integration & latency benchmarking; architecture docs. | Reviews Member 2's preprocessing scripts, evaluation splits, and metric calculations for bugs or data leakage. |
| **Member 2: `[Full Name]`** | **Data Science Lead** | ListenBrainz dataset acquisition, sampling, and data dictionary; EDA & bias checks; baseline vs. iALS and hybrid model implementation; hyperparameter tuning and offline evaluation report. | Reviews Member 1's Rust scoring logic against the Python reference implementation to ensure mathematical equivalence. |

## 3. Initial Product Backlog (User Stories)

| ID | User Story | Priority | Owner | Target Week | Acceptance Criteria |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **US-01** | As a DS researcher, I want a reproducible script to sample and clean a ListenBrainz dump so both members work on the exact same dataset. | High | Member 2 | Week 1–2 | Script downloads/parses dump, hashes user IDs, outputs Parquet + 50-row sample CSV with zero errors. |
| **US-02** | As a DS researcher, I want to benchmark Popularity and Cadenza's current `Taste` heuristic on a temporal split to establish baseline metrics. | High | Member 2 | Week 2 | Temporal 80/10/10 split implemented; `NDCG@10`, `Recall@10`, and Coverage logged for both baselines. |
| **US-03** | As a DS researcher, I want to train and evaluate Time-Decayed iALS and a Hybrid Metadata model so we can compare them fairly against the baseline. | High | Member 2 | Week 3–4 | Hyperparameter tuning completed; comparative results table generated with fixed seeds. |
| **US-04** | As an everyday listener, I want Cadenza's local listening log to cleanly record play duration, likes, and early skips so my preference profile stays accurate. | High | Member 1 | Week 2–3 | `PlayEvent` and `Skip` persistence verified with unit tests; profile data stays strictly local. |
| **US-05** | As an everyday listener, I want the improved preference scoring model integrated into Cadenza's Home feed without slowing down the app. | High | Member 1 | Week 4–5 | `cadenza-core/src/recommend` uses validated scoring weights/logic; inference runs in <50 ms locally. |
| **US-06** | As a listener, I want to see a simple summary of my recent taste profile (top genres/artists and why a shelf appears) in the UI. | Medium | Member 1 & 2 | Week 5 | Home/Stats view displays clear preference context without cluttering playback controls. |

## 4. Preliminary Schedule

| Week | Milestone | Key Deliverables |
| :--- | :--- | :--- |
| **Week 1** | Concept & Tech Foundation | Approved W1-A to W1-E package, Google Docs (Editor access), Git repo setup, verified ListenBrainz access & sample. |
| **Week 2** | Data Pipeline & Baselines | Cleaned ListenBrainz subset, EDA & bias report, temporal split, Popularity + Cadenza heuristic baseline results. |
| **Week 3** | Model Development | Time-Decayed iALS and Hybrid Collaborative-Content models implemented and tuned on validation split. |
| **Week 4** | Comparative Evaluation & Rust Port | Final test-set comparison (accuracy, diversity, coverage); port validated scoring logic into `cadenza-core`. |
| **Week 5** | Integration Testing & Demo Prep | End-to-end desktop testing in Cadenza, latency profiling, final documentation, and Prelim presentation. |

## 5. Risk Register

| Risk ID | Risk Description | Likelihood | Impact | Mitigation / Contingency Plan |
| :--- | :--- | :--- | :--- | :--- |
| **R-01** | **ListenBrainz dump size too large** for student laptops during parsing. | Medium | High | Use an incremental (daily/weekly) dump instead of the full multi-GB archive; stream-parse with Python `Polars` and filter to active users. |
| **R-02** | **Missing genre tags or MusicBrainz IDs** on a portion of tracks weakens the content branch of the hybrid model. | High | Medium | Normalize `(artist_name, track_name)` as a fallback key and reuse Cadenza's `ArtistGenres` family mapping (`core/src/recommend/genres.rs`) for missing tags. |
| **R-03** | **Mismatch between public scrobble data and local skip signals** (ListenBrainz mainly logs completed plays). | Medium | Medium | Evaluate core ranking on ListenBrainz plays, and test skip-penalty weighting separately using Cadenza's local `Skip` event logs and synthetic short-play proxies. |
| **R-04** | **Scope creep** from trying to modify Cadenza's video/DSP features alongside recommendation modeling. | Medium | High | Freeze non-recommendation Cadenza UI/DSP features for SE2; confine code changes strictly to `core/src/recommend`, `core/src/library`, and `ml/`. |
| **R-05** | **License incompatibility** if proprietary datasets or non-GPL-compatible libraries are pulled into the desktop binary. | Low | High | Use CC0 ListenBrainz data and MIT/BSD/Apache-2.0 libraries only; keep offline Python training scripts cleanly separated from the GPL-3.0 Rust binary. |

## 6. Initial Requirements and Architecture Sketch

### Functional Requirements (Core SE2 Scope)
- **FR-1:** The offline pipeline shall ingest ListenBrainz JSONL dumps, anonymize user IDs, and generate reproducible temporal train/validation/test splits.
- **FR-2:** The evaluation harness shall compute `NDCG@10`, `Recall@10`, `MAP@10`, catalog coverage, and intra-list diversity across all baseline and alternative models.
- **FR-3:** Cadenza's local library shall record playback events (`song_id`, `played_at`, `play_time`), likes, and early skips per user profile.
- **FR-4:** Cadenza's recommendation module shall rank candidate tracks and home-feed shelves locally using the validated preference model.

### Non-Functional Requirements
- **NFR-1 (Latency):** Local recommendation ranking in `cadenza-core` shall complete in under 50 ms on a standard consumer laptop CPU.
- **NFR-2 (Privacy):** All personal listening history and preference profiles shall remain stored locally on-device unless the user explicitly enables third-party scrobbling.
- **NFR-3 (Reproducibility):** All offline experiments shall use fixed random seeds and version-controlled scripts.

### System Architecture Sketch

```text
+-------------------------------------------------------------------+
|               OFFLINE DATA SCIENCE PIPELINE (Python)              |
|  [ListenBrainz CC0 Dump] -> [Polars ETL & Temporal Split]         |
|          -> [Baselines: Popularity, Heuristic]                    |
|          -> [Alternatives: Time-Decayed iALS, Hybrid Metadata]    |
|          -> [Evaluation: NDCG@10, Recall@10, Diversity, Coverage] |
+-----------------------------------+-------------------------------+
                                    | Validated Scoring Parameters /
                                    | Lightweight Item-Tag Weights
                                    v
+-------------------------------------------------------------------+
|                 CADENZA DESKTOP APPLICATION (Rust)                |
|                                                                   |
|  +-----------------------------+   +---------------------------+  |
|  | cadenza-native (wgpu UI)    |<->| cadenza-core (Backend)    |  |
|  | - Home Recommendation Rows  |   | - library/ (PlayEvent,    |  |
|  | - Listening Stats & Recap   |   |   Skip, Likes, SQLite/JSON|  |
|  | - Audio Playback & DSP      |   | - recommend/ (Preference  |  |
|  +-----------------------------+   |   Model & Hybrid Scorer)  |  |
|                                    | - integrations/ (Scrobble)|  |
|                                    +---------------------------+  |
+-------------------------------------------------------------------+
```

---

# W1-E. Weekly Project Accomplishment Report

*(Formatted according to the SE2 Prelim Week 01 Editable Form)*

| Field | Details |
| :--- | :--- |
| **Project title** | Cadenza: A Data-Driven Desktop Music System for Personalized Recommendation and Preference Modeling of Everyday Listeners |
| **Group no.** | `[Group XX]` |
| **Week / period** | 01 / Prelim |
| **Member 1** | `[Full Name – Student No.]` (SE Lead) |
| **Member 2** | `[Full Name – Student No.]` (DS Lead) |
| **Submission date** | December 23, 2026 |
| **Module** | 01 – Advanced Software Engineering |
| **Repository / tag** | `[https://github.com/<owner>/<repo>]` / `[week01-submission]` |
| **Google Docs URL** | `[Insert Google Docs URL – Editor access granted to instructor]` |

## A. Weekly Accomplishment Report

| Report Section | Accomplishments / Supporting Details |
| :--- | :--- |
| **Objectives and module application** | Defined a thesis-oriented Data Science problem centered on implicit music preference modeling for everyday desktop listeners. Grounded the proposal in CS principles (implicit matrix factorization, temporal decay, weighted reservoir sampling, and sparse data structures) and applied Module 1 software reuse principles by building on Cadenza's existing Rust desktop architecture (`cadenza-core` and `cadenza-native`) rather than writing a player from scratch. |
| **Completed technical work and evidence links** | Completed W1-A Concept Proposal, W1-B Dataset Feasibility Pack, W1-C Reuse and Technology Assessment, and W1-D Project Control Artifacts. Audited Cadenza's existing `core/src/recommend/mod.rs`, `core/src/recommend/genres.rs`, and `core/src/library/mod.rs` modules to align the data schema with ListenBrainz public dumps. Prepared the shared Google Docs proposal (with Editor access for the instructor) and updated the shared Git repository (`[Repo URL]`). |
| **Algorithm / architecture decisions and justification** | Selected ListenBrainz (CC0) over proprietary APIs to avoid scraping/licensing issues. Selected Python (`implicit`, `scikit-learn`, `polars`) for fast offline sparse-matrix benchmarking, while keeping Cadenza's Rust + `wgpu` stack for low-overhead desktop inference. Defined two baselines (Popularity and Cadenza's current 14-day exponential decay heuristic) and two alternatives (Time-Decayed iALS and a Hybrid Implicit + Metadata model). |
| **Tests, metrics, results and interpretation** | Verified ListenBrainz public dump accessibility and schema compatibility with Cadenza's `PlayEvent` and `SongItem` structs. Defined our temporal 80/10/10 evaluation protocol and candidate metrics (`NDCG@10`, `Recall@10`, `MAP@10`, Intra-List Diversity, Catalog Coverage, and local inference latency). No experimental results are reported yet; baseline and model runs are scheduled for Week 2–3. |
| **Challenges, risks, corrective actions and next steps** | Main risks identified: large raw dump sizes, missing genre metadata on niche tracks, and the lack of explicit skip timestamps in public scrobble logs. Mitigation: use an incremental dump slice with Polars, reuse Cadenza's genre-family mapper, and test skip penalties on local Cadenza logs. Next steps for Week 2: incorporate instructor feedback, run the sampling script, complete EDA, and produce baseline metrics. |

## B. Individual Contribution Record

| Member | Assigned Task / Actual Contribution | Evidence / Commit or Artifact |
| :--- | :--- | :--- |
| **1. `[Member 1 Name]`** *(SE Lead)* | Audited Cadenza's `core/src/recommend` and `core/src/library` Rust modules; drafted W1-C (Reuse & Technology Assessment), W1-D (Architecture sketch, backlog, risk register, repo README updates), and reviewed W1-A/W1-B. | `[Commit hash / PR link / W1-C & W1-D sections]` |
| **2. `[Member 2 Name]`** *(DS Lead)* | Formulated the research gap, CS foundations, and evaluation protocol in W1-A; verified ListenBrainz CC0 dataset provenance, data dictionary, ethics/privacy, and compute feasibility in W1-B; reviewed W1-C/W1-D. | `[Commit hash / PR link / W1-A & W1-B sections]` |

## C. Instructor Scoring Record
*(Left blank for instructor evaluation)*

| Criterion | Max. | Member 1 | Member 2 |
| :--- | :---: | :---: | :---: |
| Shared weekly group rubric | 80 | | |
| Individual technical contribution | 8 | | |
| Individual mastery / technical explanation | 8 | | |
| Collaboration / accountability | 4 | | |
| **Weekly score** | **100** | | |

## D. Feedback / Required Revision
*(Left blank for instructor evaluation)*

---

# AI Assistance Disclosure

In compliance with institutional academic integrity guidelines, the team discloses that an AI coding and writing assistant was used during Week 1 to help organize the proposal outline against the SE2 Week 1 handbook, inspect our existing Cadenza Rust source files (`core/src/recommend/mod.rs`, `core/src/library/mod.rs`), and refine technical wording for clarity. All project decisions, research questions, dataset selections, architecture choices, and literature references were reviewed, verified, and approved by both group members.
