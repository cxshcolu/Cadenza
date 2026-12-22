#!/usr/bin/env python3
"""Reproducible ListenBrainz download & preprocessing pipeline.

Supports:
1. Downloading a ListenBrainz public dump archive (optional --download-url).
2. Normalizing raw ListenBrainz JSONL or CSV events into the canonical schema.
3. Computing completion_ratio, skip flags, 30-minute sessions, and time-of-day buckets.
4. Producing leak-free chronological train / val / test splits per user.
"""

from __future__ import annotations

import argparse
import csv
from dataclasses import dataclass
from datetime import datetime, timezone
import json
from pathlib import Path
from typing import Iterable, List, Sequence, Tuple
import urllib.request

SKIP_COMPLETION_THRESHOLD = 0.30
SKIP_SECONDS_THRESHOLD = 30
SESSION_GAP_SECONDS = 30 * 60


@dataclass(frozen=True)
class ListenEvent:
    user_id: str
    track_id: str
    artist_id: str
    genre: str
    timestamp_utc: str
    duration_sec: int
    listened_sec: int
    completion_ratio: float
    skipped: int
    session_id: str
    time_of_day_bucket: str


def parse_utc(ts: str) -> datetime:
    if ts.endswith("Z"):
        ts = ts[:-1] + "+00:00"
    dt = datetime.fromisoformat(ts)
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt.astimezone(timezone.utc)


def time_of_day_bucket(dt: datetime) -> str:
    h = dt.hour
    if 5 <= h < 12:
        return "morning"
    if 12 <= h < 17:
        return "afternoon"
    if 17 <= h < 22:
        return "evening"
    return "late_night"


def is_skip(listened_sec: int, duration_sec: int) -> Tuple[float, int]:
    dur = max(1, int(duration_sec))
    listened = max(0, min(int(listened_sec), dur))
    ratio = round(listened / dur, 3)
    skipped = 1 if (ratio < SKIP_COMPLETION_THRESHOLD and listened < SKIP_SECONDS_THRESHOLD) else 0
    return ratio, skipped


def assign_sessions(rows: Sequence[dict]) -> List[ListenEvent]:
    """Sorts events chronologically per user and assigns 30-minute inactivity session IDs."""
    by_user: dict[str, List[dict]] = {}
    for row in rows:
        by_user.setdefault(str(row["user_id"]), []).append(row)

    out: List[ListenEvent] = []
    for uid, events in sorted(by_user.items()):
        events.sort(key=lambda r: parse_utc(str(r["timestamp_utc"])))
        session_num = 0
        prev_dt: datetime | None = None
        for r in events:
            dt = parse_utc(str(r["timestamp_utc"]))
            if prev_dt is None or (dt - prev_dt).total_seconds() > SESSION_GAP_SECONDS:
                session_num += 1
            prev_dt = dt
            dur = int(r.get("duration_sec", 200))
            listened = int(r.get("listened_sec", dur))
            ratio, skipped = is_skip(listened, dur)
            out.append(
                ListenEvent(
                    user_id=uid,
                    track_id=str(r["track_id"]),
                    artist_id=str(r["artist_id"]),
                    genre=str(r.get("genre") or "Unknown"),
                    timestamp_utc=dt.strftime("%Y-%m-%dT%H:%M:%SZ"),
                    duration_sec=dur,
                    listened_sec=max(0, min(listened, max(1, dur))),
                    completion_ratio=ratio,
                    skipped=skipped,
                    session_id=f"s_{uid}_{session_num:02d}",
                    time_of_day_bucket=time_of_day_bucket(dt),
                )
            )
    out.sort(key=lambda e: (parse_utc(e.timestamp_utc), e.user_id))
    return out


def chronological_split(
    events: Sequence[ListenEvent],
    train_ratio: float = 0.70,
    val_ratio: float = 0.15,
) -> Tuple[List[ListenEvent], List[ListenEvent], List[ListenEvent]]:
    """Strict per-user chronological split (guarantees max(train_ts) <= min(val_ts) <= min(test_ts))."""
    if not (0.0 < train_ratio < 1.0 and 0.0 <= val_ratio < 1.0 and train_ratio + val_ratio < 1.0):
        raise ValueError("train_ratio + val_ratio must be strictly less than 1.0")

    by_user: dict[str, List[ListenEvent]] = {}
    for ev in events:
        by_user.setdefault(ev.user_id, []).append(ev)

    train, val, test = [], [], []
    for uid, u_events in sorted(by_user.items()):
        u_events.sort(key=lambda e: parse_utc(e.timestamp_utc))
        n = len(u_events)
        if n < 3:
            train.extend(u_events)
            continue
        t_end = max(1, int(n * train_ratio))
        v_end = max(t_end + 1, int(n * (train_ratio + val_ratio)))
        if v_end >= n:
            v_end = n - 1
            t_end = min(t_end, v_end - 1)
        train.extend(u_events[:t_end])
        val.extend(u_events[t_end:v_end])
        test.extend(u_events[v_end:])
    return train, val, test


def load_csv(path: Path) -> List[dict]:
    with path.open("r", encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))


def load_listenbrainz_jsonl(path: Path) -> List[dict]:
    rows = []
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            obj = json.loads(line)
            meta = obj.get("track_metadata", {})
            add = meta.get("additional_info", {})
            ts = obj.get("listened_at")
            if ts is None:
                continue
            dt = datetime.fromtimestamp(int(ts), tz=timezone.utc)
            dur_ms = int(add.get("duration_ms") or 200_000)
            dur_sec = max(1, dur_ms // 1000)
            rows.append(
                {
                    "user_id": obj.get("user_name") or obj.get("user_id") or "anon",
                    "track_id": add.get("recording_mbid") or meta.get("track_name") or "unknown_track",
                    "artist_id": (add.get("artist_mbids") or [meta.get("artist_name") or "unknown_artist"])[0],
                    "genre": (add.get("tags") or ["Unknown"])[0],
                    "timestamp_utc": dt.strftime("%Y-%m-%dT%H:%M:%SZ"),
                    "duration_sec": dur_sec,
                    "listened_sec": int(add.get("listened_sec", dur_sec)),
                }
            )
    return rows


def write_csv(path: Path, events: Iterable[ListenEvent]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fields = [
        "user_id",
        "track_id",
        "artist_id",
        "genre",
        "timestamp_utc",
        "duration_sec",
        "listened_sec",
        "completion_ratio",
        "skipped",
        "session_id",
        "time_of_day_bucket",
    ]
    with path.open("w", encoding="utf-8", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=fields)
        writer.writeheader()
        for ev in events:
            writer.writerow(ev.__dict__)


def main() -> None:
    parser = argparse.ArgumentParser(description="Prepare ListenBrainz or sample listening events.")
    parser.add_argument(
        "--input",
        type=Path,
        default=Path("data/sample/listening_events_sample.csv"),
        help="Path to input CSV or ListenBrainz JSONL file.",
    )
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=Path("data/processed"),
        help="Output directory for train.csv, val.csv, test.csv.",
    )
    parser.add_argument(
        "--download-url",
        type=str,
        default=None,
        help="Optional ListenBrainz dump URL to download before preprocessing.",
    )
    args = parser.parse_args()

    src = args.input
    if args.download_url:
        src.parent.mkdir(parents=True, exist_ok=True)
        print(f"Downloading {args.download_url} -> {src} ...")
        urllib.request.urlretrieve(args.download_url, src)

    raw = load_listenbrainz_jsonl(src) if src.suffix.lower() in {".jsonl", ".json"} else load_csv(src)
    events = assign_sessions(raw)
    train, val, test = chronological_split(events)

    write_csv(args.out_dir / "train.csv", train)
    write_csv(args.out_dir / "val.csv", val)
    write_csv(args.out_dir / "test.csv", test)
    print(f"Prepared {len(events)} events -> train={len(train)}, val={len(val)}, test={len(test)} in {args.out_dir}")


if __name__ == "__main__":
    main()
