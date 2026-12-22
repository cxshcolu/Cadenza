#!/usr/bin/env python3
"""Offline Baselines and TD-SA-DR (Time-Decay, Skip-Aware, Diversity-Re-ranked) Recommender.

Evaluates:
  1. Popularity Baseline
  2. Recency-Only Baseline
  3. TD-SA-DR (Exponential Time-Decay + Skip-Aware Polarity + MMR Diversity Re-Ranking)

Metrics: Hit@K, NDCG@K, MRR@K, Intra-List Diversity (ILD), Artist Coverage.
"""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from datetime import datetime
import math
from pathlib import Path
import sys
from typing import Dict, Iterable, List, Sequence, Tuple

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from data.scripts.prepare_listenbrainz import (
    ListenEvent,
    assign_sessions,
    chronological_split,
    load_csv,
    parse_utc,
)


def time_decay_weight(delta_days: float, half_life_days: float = 14.0) -> float:
    """Exponential time-decay weight w(dt) = exp(-ln(2) * dt / half_life)."""
    if half_life_days <= 0.0:
        raise ValueError("half_life_days must be positive")
    dt = max(0.0, float(delta_days))
    lam = math.log(2.0) / half_life_days
    return math.exp(-lam * dt)


def skip_aware_weight(completion_ratio: float, skipped: int, skip_penalty: float = 0.6) -> float:
    """Maps implicit playback completion to positive preference or negative skip penalty."""
    if skipped:
        return -abs(skip_penalty)
    return max(0.05, min(1.0, float(completion_ratio)))


def item_dissimilarity(
    meta_a: Tuple[str, str],
    meta_b: Tuple[str, str],
) -> float:
    """Pairwise dissimilarity in [0, 1] using (artist_id, genre)."""
    artist_a, genre_a = meta_a
    artist_b, genre_b = meta_b
    if artist_a == artist_b:
        return 0.0
    if genre_a == genre_b:
        return 0.5
    return 1.0


def mmr_diversity_rerank(
    candidates: Sequence[Tuple[str, float]],
    track_meta: Dict[str, Tuple[str, str]],
    k: int = 10,
    alpha: float = 0.72,
    max_per_artist: int = 2,
) -> List[str]:
    """Maximal Marginal Relevance (MMR) re-ranking with per-artist cap."""
    if not candidates or k <= 0:
        return []

    max_score = max(abs(s) for _, s in candidates) or 1.0
    pool = [(tid, s / max_score) for tid, s in candidates]
    selected: List[str] = []
    artist_counts: Counter[str] = Counter()

    while pool and len(selected) < k:
        best_idx = -1
        best_val = -1e9
        for idx, (tid, rel) in enumerate(pool):
            artist, _ = track_meta.get(tid, ("unknown", "Unknown"))
            if artist_counts[artist] >= max_per_artist:
                continue
            if not selected:
                div_term = 1.0
            else:
                meta_i = track_meta.get(tid, ("unknown", "Unknown"))
                div_term = min(
                    item_dissimilarity(meta_i, track_meta.get(sel, ("unknown", "Unknown")))
                    for sel in selected
                )
            mmr_score = alpha * rel + (1.0 - alpha) * div_term
            if mmr_score > best_val:
                best_val = mmr_score
                best_idx = idx
        if best_idx < 0:
            break
        chosen_tid, _ = pool.pop(best_idx)
        selected.append(chosen_tid)
        chosen_artist, _ = track_meta.get(chosen_tid, ("unknown", "Unknown"))
        artist_counts[chosen_artist] += 1

    return selected


class PopularityRecommender:
    def __init__(self) -> None:
        self.ranked: List[str] = []

    def fit(self, train: Sequence[ListenEvent]) -> None:
        counts = Counter(e.track_id for e in train if not e.skipped)
        self.ranked = [tid for tid, _ in counts.most_common()]

    def recommend(self, _user_id: str, k: int = 10) -> List[str]:
        return self.ranked[:k]


class RecencyRecommender:
    def __init__(self, half_life_days: float = 14.0) -> None:
        self.half_life_days = half_life_days
        self.scores: Dict[str, float] = {}

    def fit(self, train: Sequence[ListenEvent]) -> None:
        if not train:
            return
        ref = max(parse_utc(e.timestamp_utc) for e in train)
        totals: Dict[str, float] = defaultdict(float)
        for ev in train:
            dt_days = (ref - parse_utc(ev.timestamp_utc)).total_seconds() / 86400.0
            totals[ev.track_id] += time_decay_weight(dt_days, self.half_life_days)
        self.scores = dict(totals)

    def recommend(self, _user_id: str, k: int = 10) -> List[str]:
        return [tid for tid, _ in sorted(self.scores.items(), key=lambda x: x[1], reverse=True)[:k]]


class TDSADRRecommender:
    """Time-Decay, Skip-Aware, Diversity-Re-ranked (TD-SA-DR) Recommender."""

    def __init__(
        self,
        half_life_days: float = 14.0,
        skip_penalty: float = 0.6,
        alpha: float = 0.72,
        max_per_artist: int = 2,
    ) -> None:
        self.half_life_days = half_life_days
        self.skip_penalty = skip_penalty
        self.alpha = alpha
        self.max_per_artist = max_per_artist
        self.track_meta: Dict[str, Tuple[str, str]] = {}
        self.global_scores: Dict[str, float] = defaultdict(float)
        self.user_artist_aff: Dict[str, Dict[str, float]] = defaultdict(lambda: defaultdict(float))
        self.user_genre_aff: Dict[str, Dict[str, float]] = defaultdict(lambda: defaultdict(float))
        self.user_track_aff: Dict[str, Dict[str, float]] = defaultdict(lambda: defaultdict(float))

    def fit(self, train: Sequence[ListenEvent]) -> None:
        if not train:
            return
        ref: datetime = max(parse_utc(e.timestamp_utc) for e in train)
        for ev in train:
            self.track_meta[ev.track_id] = (ev.artist_id, ev.genre)
            dt_days = (ref - parse_utc(ev.timestamp_utc)).total_seconds() / 86400.0
            w = time_decay_weight(dt_days, self.half_life_days) * skip_aware_weight(
                ev.completion_ratio, ev.skipped, self.skip_penalty
            )
            self.global_scores[ev.track_id] += w
            self.user_artist_aff[ev.user_id][ev.artist_id] += w
            self.user_genre_aff[ev.user_id][ev.genre] += w
            self.user_track_aff[ev.user_id][ev.track_id] += w

    def recommend(self, user_id: str, k: int = 10) -> List[str]:
        candidates: List[Tuple[str, float]] = []
        u_art = self.user_artist_aff.get(user_id, {})
        u_gen = self.user_genre_aff.get(user_id, {})
        u_trk = self.user_track_aff.get(user_id, {})

        for tid, (artist, genre) in self.track_meta.items():
            # suppress strongly skipped tracks for this listener
            if u_trk.get(tid, 0.0) < -0.25:
                continue
            score = (
                0.45 * self.global_scores.get(tid, 0.0)
                + 0.35 * u_art.get(artist, 0.0)
                + 0.20 * u_gen.get(genre, 0.0)
            )
            candidates.append((tid, score))

        candidates.sort(key=lambda x: x[1], reverse=True)
        return mmr_diversity_rerank(
            candidates,
            self.track_meta,
            k=k,
            alpha=self.alpha,
            max_per_artist=self.max_per_artist,
        )


def evaluate_model(
    model,
    test: Sequence[ListenEvent],
    track_meta: Dict[str, Tuple[str, str]],
    k: int = 5,
) -> Dict[str, float]:
    truth_by_user: Dict[str, set[str]] = defaultdict(set)
    for ev in test:
        if not ev.skipped:
            truth_by_user[ev.user_id].add(ev.track_id)

    hits, ndcgs, mrrs, ilds = [], [], [], []
    recommended_artists: set[str] = set()
    all_artists = {artist for artist, _ in track_meta.values()}

    for uid, relevant in truth_by_user.items():
        if not relevant:
            continue
        recs = model.recommend(uid, k=k)
        hit = 1.0 if any(r in relevant for r in recs) else 0.0
        hits.append(hit)

        dcg = sum(1.0 / math.log2(idx + 2) for idx, r in enumerate(recs) if r in relevant)
        idcg = sum(1.0 / math.log2(idx + 2) for idx in range(min(len(relevant), k)))
        ndcgs.append(dcg / idcg if idcg > 0 else 0.0)

        rr = next((1.0 / (idx + 1) for idx, r in enumerate(recs) if r in relevant), 0.0)
        mrrs.append(rr)

        for r in recs:
            artist, _ = track_meta.get(r, ("unknown", "Unknown"))
            recommended_artists.add(artist)

        if len(recs) >= 2:
            pairs = [
                item_dissimilarity(
                    track_meta.get(recs[i], ("unknown", "Unknown")),
                    track_meta.get(recs[j], ("unknown", "Unknown")),
                )
                for i in range(len(recs))
                for j in range(i + 1, len(recs))
            ]
            ilds.append(sum(pairs) / len(pairs))

    n = max(1, len(hits))
    return {
        f"Hit@{k}": sum(hits) / n,
        f"NDCG@{k}": sum(ndcgs) / n,
        f"MRR@{k}": sum(mrrs) / n,
        "ILD": sum(ilds) / max(1, len(ilds)),
        "ArtistCoverage": len(recommended_artists) / max(1, len(all_artists)),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="Run offline baseline vs TD-SA-DR evaluation.")
    parser.add_argument(
        "--input",
        type=Path,
        default=Path("data/sample/listening_events_sample.csv"),
        help="Input listening events CSV.",
    )
    parser.add_argument("--k", type=int, default=5, help="Top-K cutoff for ranking metrics.")
    args = parser.parse_args()

    events = assign_sessions(load_csv(args.input))
    train, _val, test = chronological_split(events)
    track_meta = {e.track_id: (e.artist_id, e.genre) for e in events}

    models = [
        ("Popularity", PopularityRecommender()),
        ("Recency-Only", RecencyRecommender(half_life_days=14.0)),
        ("TD-SA-DR", TDSADRRecommender(half_life_days=14.0, skip_penalty=0.6, alpha=0.72, max_per_artist=2)),
    ]

    print(f"Dataset: {args.input} (train={len(train)}, test={len(test)}, K={args.k})")
    print("-" * 74)
    for name, model in models:
        model.fit(train)
        metrics = evaluate_model(model, test, track_meta, k=args.k)
        summary = " | ".join(f"{m}: {v:.3f}" for m, v in metrics.items())
        print(f"{name:<14} | {summary}")


if __name__ == "__main__":
    main()
