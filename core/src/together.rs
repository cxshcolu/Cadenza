// Listen Together core — lightweight LAN room sync protocol (UDP/JSON state frames)
// Allows multiple Cadenza instances on the same network to share a room clock & playback state.

use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;

pub const DEFAULT_ROOM_PORT: u16 = 47810;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomState {
    pub room_code: String,
    pub host: String,
    pub video_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub position_secs: f64,
    pub playing: bool,
    // host wall clock in unix milliseconds when position_secs was sampled
    pub sent_at_ms: i64,
}

impl RoomState {
    pub fn now_ms() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
    }

    // estimates the live position on a listener's clock compensating for network transit
    pub fn live_position(&self, now_ms: i64) -> f64 {
        if !self.playing {
            return self.position_secs.max(0.0);
        }
        let elapsed = (now_ms - self.sent_at_ms).max(0) as f64 / 1000.0;
        (self.position_secs + elapsed).max(0.0)
    }
}

pub async fn broadcast_state(port: u16, state: &RoomState) -> Result<(), String> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?;
    sock.set_broadcast(true).map_err(|e| e.to_string())?;
    let payload = serde_json::to_vec(state).map_err(|e| e.to_string())?;
    let target: SocketAddr = format!("255.255.255.255:{port}").parse().map_err(|e| format!("{e}"))?;
    sock.send_to(&payload, target).await.map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn listen_once(port: u16, room_code: &str) -> Result<Option<RoomState>, String> {
    let sock = UdpSocket::bind(format!("0.0.0.0:{port}")).await.map_err(|e| e.to_string())?;
    let mut buf = [0u8; 4096];
    let (n, _) = sock.recv_from(&mut buf).await.map_err(|e| e.to_string())?;
    let state: RoomState = serde_json::from_slice(&buf[..n]).map_err(|e| e.to_string())?;
    Ok((state.room_code.eq_ignore_ascii_case(room_code)).then_some(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_position_advances_only_while_playing() {
        let mut s = RoomState {
            room_code: "ABCD".into(),
            host: "Studio".into(),
            video_id: Some("vid1".into()),
            title: "Track".into(),
            artist: "Artist".into(),
            position_secs: 10.0,
            playing: true,
            sent_at_ms: 1000,
        };
        assert!((s.live_position(3500) - 12.5).abs() < 1e-4);
        s.playing = false;
        assert!((s.live_position(9000) - 10.0).abs() < 1e-4);
    }
}
