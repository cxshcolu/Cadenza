-- ============================================================================
-- Cadenza Supabase — Organized Schemas, User Overview, Time Listened & RLS
-- Safe to run in Cadenza Supabase -> SQL Editor -> Run.
-- Keeps all core app tables in `public` untouched so Mobile, Desktop, Website,
-- and Discord Bot continue working with zero breaking changes.
-- ============================================================================

-- 1. Create a dedicated `analytics` schema to keep your `public` table list clean
CREATE SCHEMA IF NOT EXISTS analytics;
GRANT USAGE ON SCHEMA analytics TO anon, authenticated, service_role;

-- 2. Move old `public.v_*` views out of `public` so `public` only shows core app tables
DROP VIEW IF EXISTS public.v_user_time_listened;
DROP VIEW IF EXISTS public.v_monthly_time_listened;
DROP VIEW IF EXISTS public.v_listening_history_readable;

-- 3. Helper function to format seconds cleanly ("Xd Xh Xm" / "Xh Xm" / "Xm Xs")
CREATE OR REPLACE FUNCTION public.format_listen_time(total_secs BIGINT)
RETURNS TEXT
LANGUAGE SQL
IMMUTABLE
AS $$
  SELECT CASE
    WHEN COALESCE(total_secs, 0) >= 86400 THEN
      (total_secs / 86400)::TEXT || 'd ' ||
      ((total_secs % 86400) / 3600)::TEXT || 'h ' ||
      ((total_secs % 3600) / 60)::TEXT || 'm'
    WHEN COALESCE(total_secs, 0) >= 3600 THEN
      (total_secs / 3600)::TEXT || 'h ' ||
      ((total_secs % 3600) / 60)::TEXT || 'm'
    WHEN COALESCE(total_secs, 0) >= 60 THEN
      (total_secs / 60)::TEXT || 'm ' ||
      (total_secs % 60)::TEXT || 's'
    ELSE
      COALESCE(total_secs, 0)::TEXT || 's'
  END;
$$;

-- 4. Performance indexes for fast queries and dashboards
CREATE INDEX IF NOT EXISTS idx_ulh_userid_played_at
  ON public.user_listening_history (userid, played_at DESC);
CREATE INDEX IF NOT EXISTS idx_ulh_played_at
  ON public.user_listening_history (played_at DESC);
CREATE INDEX IF NOT EXISTS idx_user_devices_last_seen
  ON public.user_devices (last_seen_at DESC);
CREATE INDEX IF NOT EXISTS idx_user_devices_userid
  ON public.user_devices (userid);
CREATE INDEX IF NOT EXISTS idx_user_playlists_userid
  ON public.user_playlists (userid);
CREATE INDEX IF NOT EXISTS idx_user_liked_songs_userid
  ON public.user_liked_songs (userid);

-- 5. Enable RLS on tables currently showing "UNRESTRICTED" (preserving app sync access)
ALTER TABLE public.user_devices ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.user_listening_history ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.user_live_session ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.user_sync_state ENABLE ROW LEVEL SECURITY;

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'public' AND tablename = 'user_devices' AND policyname = 'cadenza_app_access') THEN
    CREATE POLICY cadenza_app_access ON public.user_devices FOR ALL TO anon, authenticated USING (true) WITH CHECK (true);
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'public' AND tablename = 'user_listening_history' AND policyname = 'cadenza_app_access') THEN
    CREATE POLICY cadenza_app_access ON public.user_listening_history FOR ALL TO anon, authenticated USING (true) WITH CHECK (true);
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'public' AND tablename = 'user_live_session' AND policyname = 'cadenza_app_access') THEN
    CREATE POLICY cadenza_app_access ON public.user_live_session FOR ALL TO anon, authenticated USING (true) WITH CHECK (true);
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'public' AND tablename = 'user_sync_state' AND policyname = 'cadenza_app_access') THEN
    CREATE POLICY cadenza_app_access ON public.user_sync_state FOR ALL TO anon, authenticated USING (true) WITH CHECK (true);
  END IF;
END $$;

-- 6. Master User Overview (All Users + Playlists + Liked + Devices + Time Listened)
CREATE OR REPLACE VIEW analytics.user_overview
WITH (security_invoker = true) AS
WITH all_users AS (
  SELECT userid FROM public.user_listening_history
  UNION
  SELECT userid FROM public.user_playlists
  UNION
  SELECT userid FROM public.user_liked_songs
  UNION
  SELECT userid FROM public.user_devices
),
listen_agg AS (
  SELECT
    userid,
    COUNT(*) AS total_plays,
    COUNT(DISTINCT song_id) AS unique_tracks,
    SUM(GREATEST(COALESCE(duration_secs, 0), 0))::BIGINT AS total_secs,
    MAX(played_at) AS last_played_ms
  FROM public.user_listening_history
  WHERE COALESCE(duration_secs, 0) > 0
  GROUP BY userid
),
pl_agg AS (
  SELECT userid, COUNT(*) AS playlists_count
  FROM public.user_playlists
  GROUP BY userid
),
like_agg AS (
  SELECT userid, COUNT(*) AS liked_songs_count
  FROM public.user_liked_songs
  GROUP BY userid
),
dev_agg AS (
  SELECT userid, COUNT(*) AS devices_count, MAX(last_seen_at) AS last_seen_ms
  FROM public.user_devices
  GROUP BY userid
)
SELECT
  u.userid,
  COALESCE(l.total_plays, 0) AS total_plays,
  COALESCE(l.unique_tracks, 0) AS unique_tracks,
  public.format_listen_time(COALESCE(l.total_secs, 0)) AS time_listened,
  ROUND((COALESCE(l.total_secs, 0)::NUMERIC / 3600.0), 2) AS total_hours,
  COALESCE(p.playlists_count, 0) AS playlists,
  COALESCE(k.liked_songs_count, 0) AS liked_songs,
  COALESCE(d.devices_count, 0) AS devices,
  CASE
    WHEN GREATEST(COALESCE(l.last_played_ms, 0), COALESCE(d.last_seen_ms, 0)) > 0
    THEN TO_TIMESTAMP(GREATEST(COALESCE(l.last_played_ms, 0), COALESCE(d.last_seen_ms, 0)) / 1000.0) AT TIME ZONE 'UTC'
    ELSE NULL
  END AS last_active_utc
FROM all_users u
LEFT JOIN listen_agg l ON l.userid = u.userid
LEFT JOIN pl_agg p ON p.userid = u.userid
LEFT JOIN like_agg k ON k.userid = u.userid
LEFT JOIN dev_agg d ON d.userid = u.userid
ORDER BY COALESCE(l.total_secs, 0) DESC, u.userid ASC;

-- 7. Organized All-Time Time Listened Leaderboard
CREATE OR REPLACE VIEW analytics.time_listened
WITH (security_invoker = true) AS
SELECT
  h.userid,
  COUNT(*) AS total_plays,
  COUNT(DISTINCT h.song_id) AS unique_tracks,
  public.format_listen_time(SUM(GREATEST(COALESCE(h.duration_secs, 0), 0))::BIGINT) AS time_listened,
  ROUND((SUM(GREATEST(COALESCE(h.duration_secs, 0), 0))::NUMERIC / 3600.0), 2) AS total_hours,
  ROUND((SUM(GREATEST(COALESCE(h.duration_secs, 0), 0))::NUMERIC / 60.0), 1) AS total_minutes,
  ROUND(
    (SUM(GREATEST(COALESCE(h.duration_secs, 0), 0))::NUMERIC / NULLIF(COUNT(*), 0)) / 60.0,
    2
  ) AS avg_mins_per_play,
  TO_TIMESTAMP(MIN(h.played_at) / 1000.0) AT TIME ZONE 'UTC' AS first_played_utc,
  TO_TIMESTAMP(MAX(h.played_at) / 1000.0) AT TIME ZONE 'UTC' AS last_played_utc
FROM public.user_listening_history h
WHERE COALESCE(h.duration_secs, 0) > 0
GROUP BY h.userid
ORDER BY SUM(GREATEST(COALESCE(h.duration_secs, 0), 0)) DESC;

-- 8. Organized Monthly Time Listened Breakdown
CREATE OR REPLACE VIEW analytics.monthly_time_listened
WITH (security_invoker = true) AS
SELECT
  TO_CHAR(TO_TIMESTAMP(h.played_at / 1000.0) AT TIME ZONE 'UTC', 'YYYY-MM') AS month_key,
  TO_CHAR(TO_TIMESTAMP(h.played_at / 1000.0) AT TIME ZONE 'UTC', 'Mon YYYY') AS month_label,
  h.userid,
  COUNT(*) AS plays,
  COUNT(DISTINCT h.song_id) AS unique_tracks,
  public.format_listen_time(SUM(GREATEST(COALESCE(h.duration_secs, 0), 0))::BIGINT) AS time_listened,
  ROUND((SUM(GREATEST(COALESCE(h.duration_secs, 0), 0))::NUMERIC / 3600.0), 2) AS total_hours,
  ROUND((SUM(GREATEST(COALESCE(h.duration_secs, 0), 0))::NUMERIC / 60.0), 1) AS total_minutes
FROM public.user_listening_history h
WHERE COALESCE(h.duration_secs, 0) > 0
GROUP BY 1, 2, h.userid
ORDER BY month_key DESC, SUM(GREATEST(COALESCE(h.duration_secs, 0), 0)) DESC;

-- 9. Clean Human-Readable Listening History
CREATE OR REPLACE VIEW analytics.listening_history
WITH (security_invoker = true) AS
SELECT
  h.userid,
  COALESCE(h.song_json->>'title', h.song_id) AS track_title,
  COALESCE(
    h.song_json->>'artist',
    (
      SELECT STRING_AGG(a->>'name', ', ')
      FROM JSONB_ARRAY_ELEMENTS(
        CASE
          WHEN JSONB_TYPEOF(h.song_json->'artists') = 'array' THEN h.song_json->'artists'
          ELSE '[]'::JSONB
        END
      ) AS a
    ),
    'Unknown Artist'
  ) AS artist,
  public.format_listen_time(GREATEST(COALESCE(h.duration_secs, 0), 0)::BIGINT) AS listened_for,
  GREATEST(COALESCE(h.duration_secs, 0), 0) AS duration_secs,
  TO_TIMESTAMP(h.played_at / 1000.0) AT TIME ZONE 'UTC' AS played_at_utc,
  h.song_id
FROM public.user_listening_history h
ORDER BY h.played_at DESC;

GRANT SELECT ON ALL TABLES IN SCHEMA analytics TO anon, authenticated, service_role;
