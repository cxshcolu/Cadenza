"""Unit tests for exponential time-decay logic, skip filters, chronological splits, and MMR diversity."""

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from data.scripts.prepare_listenbrainz import (
    assign_sessions,
    chronological_split,
    is_skip,
    load_csv,
    parse_utc,
)
from experiments.td_sa_dr import (
    TDSADRRecommender,
    mmr_diversity_rerank,
    skip_aware_weight,
    time_decay_weight,
)


class TestTimeDecay(unittest.TestCase):
    def test_decay_is_monotonically_decreasing(self) -> None:
        w0 = time_decay_weight(0.0, half_life_days=14.0)
        w14 = time_decay_weight(14.0, half_life_days=14.0)
        w28 = time_decay_weight(28.0, half_life_days=14.0)
        self.assertAlmostEqual(w0, 1.0, places=6)
        self.assertAlmostEqual(w14, 0.5, places=6)
        self.assertAlmostEqual(w28, 0.25, places=6)
        self.assertGreater(w0, w14)
        self.assertGreater(w14, w28)

    def test_invalid_half_life_raises(self) -> None:
        with self.assertRaises(ValueError):
            time_decay_weight(5.0, half_life_days=0.0)


class TestSkipFilters(unittest.TestCase):
    def test_early_skip_flagged_and_penalized(self) -> None:
        ratio, skipped = is_skip(listened_sec=18, duration_sec=200)
        self.assertEqual(skipped, 1)
        self.assertLess(ratio, 0.30)
        self.assertLess(skip_aware_weight(ratio, skipped), 0.0)

    def test_engaged_play_not_skipped(self) -> None:
        ratio, skipped = is_skip(listened_sec=185, duration_sec=200)
        self.assertEqual(skipped, 0)
        self.assertGreater(ratio, 0.90)
        self.assertGreater(skip_aware_weight(ratio, skipped), 0.90)


class TestChronologicalSplit(unittest.TestCase):
    def test_sample_csv_has_50_rows_and_zero_future_leakage(self) -> None:
        sample = ROOT / "data" / "sample" / "listening_events_sample.csv"
        raw = load_csv(sample)
        self.assertEqual(len(raw), 50)

        events = assign_sessions(raw)
        train, val, test = chronological_split(events, train_ratio=0.70, val_ratio=0.15)
        self.assertEqual(len(train) + len(val) + len(test), len(events))

        users = {e.user_id for e in events}
        for uid in users:
            t_times = [parse_utc(e.timestamp_utc) for e in train if e.user_id == uid]
            v_times = [parse_utc(e.timestamp_utc) for e in val if e.user_id == uid]
            te_times = [parse_utc(e.timestamp_utc) for e in test if e.user_id == uid]
            self.assertTrue(t_times and v_times and te_times)
            self.assertLessEqual(max(t_times), min(v_times))
            self.assertLessEqual(max(v_times), min(te_times))


class TestDiversityRerank(unittest.TestCase):
    def test_mmr_respects_per_artist_cap(self) -> None:
        candidates = [
            ("t1", 1.00),
            ("t2", 0.98),
            ("t3", 0.95),
            ("t4", 0.80),
            ("t5", 0.75),
        ]
        meta = {
            "t1": ("art_A", "Hip-Hop"),
            "t2": ("art_A", "Hip-Hop"),
            "t3": ("art_A", "Hip-Hop"),
            "t4": ("art_B", "R&B"),
            "t5": ("art_C", "Pop"),
        }
        ranked = mmr_diversity_rerank(candidates, meta, k=4, alpha=0.70, max_per_artist=2)
        artists = [meta[t][0] for t in ranked]
        self.assertLessEqual(artists.count("art_A"), 2)
        self.assertIn("t4", ranked)
        self.assertIn("t5", ranked)

    def test_td_sa_dr_suppresses_skipped_tracks(self) -> None:
        sample = ROOT / "data" / "sample" / "listening_events_sample.csv"
        events = assign_sessions(load_csv(sample))
        train, _, _ = chronological_split(events)
        model = TDSADRRecommender()
        model.fit(train)
        recs = model.recommend("u_001", k=5)
        # trk_102 was explicitly skipped by u_001 in train
        self.assertNotIn("trk_102", recs)
        self.assertGreater(len(recs), 0)


if __name__ == "__main__":
    unittest.main()
