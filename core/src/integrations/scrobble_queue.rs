// persistent offline scrobble queue, matching android's ScrobbleQueue.kt
// each play remembers which services still need it so one service being down never blocks another

use crate::integrations::scrobble::{self, Accounts, Listen};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;

const MAX_PLAYS: usize = 5000;
// last.fm rejects scrobbles older than 14 days
const LASTFM_MAX_AGE_SECS: i64 = 14 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Site {
    Lastfm,
    Listenbrainz,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingScrobble {
    pub listen: Listen,
    pub sites: BTreeSet<Site>,
}

pub struct ScrobbleQueue {
    path: PathBuf,
    inner: Mutex<Vec<PendingScrobble>>,
}

impl ScrobbleQueue {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join("scrobble_queue.json");
        let loaded = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<PendingScrobble>>(&s).ok())
            .unwrap_or_default();
        Self { path, inner: Mutex::new(loaded) }
    }

    pub async fn len(&self) -> usize {
        self.inner.lock().await.len()
    }

    pub async fn enqueue(&self, listen: Listen, sites: BTreeSet<Site>) {
        if sites.is_empty() {
            return;
        }
        let mut plays = self.inner.lock().await;
        plays.push(PendingScrobble { listen, sites });
        if plays.len() > MAX_PLAYS {
            let drop_n = plays.len() - MAX_PLAYS;
            plays.drain(0..drop_n);
        }
        save_atomic(&self.path, &plays);
    }

    pub async fn flush(&self, http: &reqwest::Client, accounts: &Accounts, now_unix: i64) -> usize {
        let batch = {
            let mut plays = self.inner.lock().await;
            let before = plays.len();
            // drop last.fm entries older than 14 days without removing them for listenbrainz
            for p in plays.iter_mut() {
                if p.sites.contains(&Site::Lastfm) && now_unix - p.listen.started_at > LASTFM_MAX_AGE_SECS {
                    p.sites.remove(&Site::Lastfm);
                }
            }
            plays.retain(|p| !p.sites.is_empty());
            if plays.len() != before {
                save_atomic(&self.path, &plays);
            }
            plays.iter().take(20).cloned().collect::<Vec<_>>()
        };

        if batch.is_empty() {
            return 0;
        }

        let mut sent_updates: Vec<(i64, String, String, BTreeSet<Site>)> = Vec::new();
        for item in &batch {
            let mut done = BTreeSet::new();
            if item.sites.contains(&Site::Lastfm) && accounts.lastfm_ready() {
                let only_lfm = Accounts {
                    lastfm_key: accounts.lastfm_key.clone(),
                    lastfm_secret: accounts.lastfm_secret.clone(),
                    lastfm_session: accounts.lastfm_session.clone(),
                    listenbrainz_token: String::new(),
                };
                if scrobble::scrobble(http, &only_lfm, &item.listen).await.is_ok() {
                    done.insert(Site::Lastfm);
                }
            }
            if item.sites.contains(&Site::Listenbrainz) && accounts.listenbrainz_ready() {
                let only_lb = Accounts {
                    lastfm_key: String::new(),
                    lastfm_secret: String::new(),
                    lastfm_session: String::new(),
                    listenbrainz_token: accounts.listenbrainz_token.clone(),
                };
                if scrobble::scrobble(http, &only_lb, &item.listen).await.is_ok() {
                    done.insert(Site::Listenbrainz);
                }
            }
            if !done.is_empty() {
                sent_updates.push((item.listen.started_at, item.listen.title.clone(), item.listen.artist.clone(), done));
            }
        }

        let mut plays = self.inner.lock().await;
        if !sent_updates.is_empty() {
            for p in plays.iter_mut() {
                for (ts, title, artist, done) in &sent_updates {
                    if p.listen.started_at == *ts && p.listen.title == *title && p.listen.artist == *artist {
                        for s in done {
                            p.sites.remove(s);
                        }
                    }
                }
            }
            plays.retain(|p| !p.sites.is_empty());
            save_atomic(&self.path, &plays);
        }
        plays.len()
    }
}

fn save_atomic(path: &Path, plays: &[PendingScrobble]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if let Ok(bytes) = serde_json::to_vec(plays) {
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(ts: i64, title: &str) -> Listen {
        Listen {
            title: title.into(),
            artist: "Artist".into(),
            album: None,
            duration_secs: Some(200),
            started_at: ts,
            video_id: None,
        }
    }

    #[tokio::test]
    async fn persists_and_expires_old_lastfm_entries() {
        let dir = std::env::temp_dir().join(format!("mochy-scrobble-test-{}", uuid::Uuid::new_v4()));
        let q = ScrobbleQueue::open(&dir);
        let mut sites = BTreeSet::new();
        sites.insert(Site::Lastfm);
        sites.insert(Site::Listenbrainz);
        q.enqueue(sample(100, "Old Song"), sites).await;
        assert_eq!(q.len().await, 1);

        // reopen from disk
        let q2 = ScrobbleQueue::open(&dir);
        assert_eq!(q2.len().await, 1);

        // flush with empty accounts expires Lastfm (>14 days) while preserving Listenbrainz
        let http = reqwest::Client::new();
        let left = q2.flush(&http, &Accounts::default(), 100 + LASTFM_MAX_AGE_SECS + 10).await;
        assert_eq!(left, 1);
        let plays = q2.inner.lock().await;
        assert!(!plays[0].sites.contains(&Site::Lastfm));
        assert!(plays[0].sites.contains(&Site::Listenbrainz));
        drop(plays);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
