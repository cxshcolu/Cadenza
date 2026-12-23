# Setting Up SQLite & Supabase for Cadenza

## 1. Embedded SQLite (Zero Manual Setup)

Cadenza bundles SQLite via `rusqlite = { version = "0.42", features = ["bundled"] }`, so **you do not need to install SQLite separately**.

- On first launch, Cadenza automatically creates `cadenza_events.db` inside its local data directory (`%APPDATA%\...` on Windows) in **WAL mode** with indexes on `started_at`, `track_id`, and `(artist_name, skipped)`.
- Plays, likes, and early skips (`< 30s` and `< 30%` of track duration) are written automatically.
- To run the automated `< 100 ms` 10,000-event latency benchmark:

```powershell
cargo test -p cadenza-core td_sa_dr -- --nocapture
```

---

## 2. Supabase (Free Tier) Setup for Google OAuth & Opt-In Telemetry

### Step A — Create the Supabase Project
1. Go to [supabase.com](https://supabase.com) and create a free project (e.g., `cadenza`).
2. Copy your **Project URL** (`https://<project-ref>.supabase.co`) and **Publishable / Anon Key** from **Project Settings → API**.

### Step B — Create the `listening_events` Table (SQL Editor)
Open **SQL Editor** in Supabase and run:

```sql
create table if not exists public.listening_events (
  id bigint generated always as identity primary key,
  hashed_user_id text not null,
  track_id text not null,
  track_title text not null,
  artist_name text not null,
  played_at_unix bigint not null,
  listened_sec bigint not null,
  duration_sec bigint,
  skipped boolean not null default false,
  created_at timestamptz not null default now()
);

create index if not exists idx_listening_events_user on public.listening_events(hashed_user_id);
create index if not exists idx_listening_events_time on public.listening_events(played_at_unix desc);

alter table public.listening_events enable row level security;

-- Allow opt-in pseudonymous inserts and self-service deletion by hashed_user_id (RA 10173)
create policy "Allow anonymous telemetry insert"
  on public.listening_events for insert
  to anon, authenticated
  with check (char_length(hashed_user_id) = 64);

create policy "Allow deletion by hashed_user_id"
  on public.listening_events for delete
  to anon, authenticated
  using (char_length(hashed_user_id) = 64);
```

### Step C — Enable Google (Gmail) OAuth in Supabase Auth
1. In Supabase Dashboard → **Authentication → URL Configuration**:
   - Add `http://127.0.0.1:48272/callback` to **Redirect URLs**.
2. In **Authentication → Providers → Google**:
   - Toggle **Google** ON and paste your Google Cloud OAuth Client ID & Secret (with Google's authorized redirect URI set to `https://<project-ref>.supabase.co/auth/v1/callback`).

### Step D — Connect Cadenza
You have two options:
- **Runtime (Easiest):** Open Cadenza → **Preferences → Advanced → Privacy & Telemetry (Supabase)**, paste your **Project URL** and **Anon Key**, and optionally flip **Opt-in anonymized telemetry** ON.
- **Build-time (For Release `.exe`):** Set environment variables before `cargo build --release`:
  ```powershell
  $env:SUPABASE_URL = "https://<project-ref>.supabase.co"
  $env:SUPABASE_ANON_KEY = "<your-anon-key>"
  cargo build --release
  ```


---

## Account Bindings & Cloud-Synced Playlists (Run in Supabase SQL Editor)

Run the SQL below in your Supabase **SQL Editor** to enable:
- **Conflict-safe Account Bindings** (`resolve_account_id` + `unbind_account_provider` so Discord & Google never mix up two different `CD-*` accounts)
- **Cloud-Synced Playlists (`user_playlists`)** and **Cloud-Synced Liked Songs (`user_liked_songs`)** per `CD-*` account

```sql
-- 1. Conflict-safe Account ID resolver (prevents mixing two different CD-* accounts)
create or replace function public.resolve_account_id(
  p_discord_id text default null,
  p_google_id text default null
)
returns text
language plpgsql
security definer
as $$
declare
  v_discord_uid text;
  v_google_uid text;
  v_uid text;
  v_next bigint;
begin
  if p_discord_id is not null and btrim(p_discord_id) <> '' then
    select userid into v_discord_uid from public.cadenza_accounts where discord_id = p_discord_id limit 1;
  end if;
  if p_google_id is not null and btrim(p_google_id) <> '' then
    select userid into v_google_uid from public.cadenza_accounts where google_id = p_google_id limit 1;
  end if;

  -- Prevent silently mixing two different registered Cadenza accounts
  if v_discord_uid is not null and v_google_uid is not null and v_discord_uid <> v_google_uid then
    raise exception 'CONFLICT: This provider is already bound to another Cadenza account (%).', v_google_uid;
  end if;

  v_uid := coalesce(v_discord_uid, v_google_uid);

  if v_uid is not null then
    update public.cadenza_accounts
    set
      discord_id = coalesce(discord_id, nullif(btrim(p_discord_id), '')),
      google_id  = coalesce(google_id,  nullif(btrim(p_google_id),  '')),
      updated_at = now()
    where userid = v_uid;
    return v_uid;
  end if;

  v_next := nextval('public.cadenza_account_seq');
  v_uid := 'CD-' || v_next::text;
  insert into public.cadenza_accounts (userid, discord_id, google_id)
  values (v_uid, nullif(btrim(p_discord_id), ''), nullif(btrim(p_google_id), ''));
  return v_uid;
end;
$$;

-- 2. Cleanly unbind Discord or Google from a CD-* account so another email/Discord can be bound safely
create or replace function public.unbind_account_provider(
  p_userid text,
  p_provider text
)
returns boolean
language plpgsql
security definer
as $$
begin
  if p_provider = 'discord' then
    update public.cadenza_accounts set discord_id = null, updated_at = now() where userid = p_userid;
  elsif p_provider = 'google' then
    update public.cadenza_accounts set google_id = null, updated_at = now() where userid = p_userid;
  else
    return false;
  end if;
  return true;
end;
$$;

grant execute on function public.resolve_account_id(text, text) to anon, authenticated;
grant execute on function public.unbind_account_provider(text, text) to anon, authenticated;

-- 3. Cloud-Synced Playlists per CD-* account
create table if not exists public.user_playlists (
  id text primary key,
  userid text not null,
  name text not null,
  description text,
  is_pinned boolean not null default false,
  cover text,
  songs_json jsonb not null default '[]'::jsonb,
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

create index if not exists idx_user_playlists_userid on public.user_playlists(userid);

alter table public.user_playlists enable row level security;
drop policy if exists "cadenza_playlists_all" on public.user_playlists;
create policy "cadenza_playlists_all" on public.user_playlists
  for all to anon, authenticated using (true) with check (true);

-- 4. Cloud-Synced Liked Songs per CD-* account
create table if not exists public.user_liked_songs (
  userid text not null,
  song_id text not null,
  song_json jsonb not null,
  liked_at bigint not null default 0,
  deleted_at timestamptz,
  primary key (userid, song_id)
);

create index if not exists idx_user_liked_userid on public.user_liked_songs(userid);

alter table public.user_liked_songs enable row level security;
drop policy if exists "cadenza_liked_all" on public.user_liked_songs;
create policy "cadenza_liked_all" on public.user_liked_songs
  for all to anon, authenticated using (true) with check (true);
```
