//! ログイン試行の回数制限。1台構成なのでメモリ上だけで数える（再起動するとリセットされる）。
use axum::http::HeaderMap;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const WINDOW_MINUTES: u64 = 15;
const WINDOW: Duration = Duration::from_secs(WINDOW_MINUTES * 60);
/// 同じ接続元から同じユーザー名への失敗。ユーザー名単独では数えない（他人が本人を締め出せるため）。
const MAX_PER_ACCOUNT: usize = 5;
/// 同じ接続元からの失敗の合計。家族が同じ回線を使うので、上より緩くする。
const MAX_PER_CLIENT: usize = 20;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    client: String,
    username: Option<String>,
}

#[derive(Clone, Default)]
pub struct LoginLimiter(Arc<Mutex<HashMap<Key, Vec<Instant>>>>);

/// 許可された1回分の試行。成功したら`LoginLimiter::succeed`に渡して取り消す。
pub struct Attempt {
    account: Key,
    client: Key,
    at: Instant,
}

impl LoginLimiter {
    /// 試行を記録する。上限に達していれば`None`。
    /// 並行リクエストで上限をすり抜けられないよう、パスワード照合の前に数える。
    pub fn begin(&self, client: &str, username: &str, now: Instant) -> Option<Attempt> {
        let client_key = Key {
            client: client.to_string(),
            username: None,
        };
        let account_key = Key {
            client: client.to_string(),
            username: Some(username.chars().take(64).collect()),
        };
        let mut attempts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        attempts.retain(|_, times| {
            times.retain(|t| now.duration_since(*t) < WINDOW);
            !times.is_empty()
        });
        let count = |key: &Key| attempts.get(key).map_or(0, Vec::len);
        if count(&account_key) >= MAX_PER_ACCOUNT || count(&client_key) >= MAX_PER_CLIENT {
            return None;
        }
        for key in [&account_key, &client_key] {
            attempts.entry(key.clone()).or_default().push(now);
        }
        Some(Attempt {
            account: account_key,
            client: client_key,
            at: now,
        })
    }

    /// 成功した試行を失敗の数から外す。接続元の合計は、この1回分だけ戻す
    /// （自分のアカウントでログインして、他人への失敗回数を消せないようにする）。
    pub fn succeed(&self, attempt: Attempt) {
        let mut attempts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        attempts.remove(&attempt.account);
        if let Some(times) = attempts.get_mut(&attempt.client) {
            if let Some(i) = times.iter().position(|t| *t == attempt.at) {
                times.remove(i);
            }
        }
    }
}

/// 接続元。`Fly-Client-IP`はFly.ioのプロキシが必ず上書きするので偽装できない。
/// IPv6は1契約に/64が割り当てられるため、上位64ビットだけを見る。
pub fn client_id(headers: &HeaderMap) -> String {
    let ip = headers
        .get("fly-client-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<IpAddr>().ok());
    match ip {
        Some(IpAddr::V6(v6)) if v6.to_ipv4_mapped().is_none() => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
        Some(ip) => ip.to_canonical().to_string(),
        None => "unknown".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_after_five_failures_and_recovers_after_the_window() {
        let limiter = LoginLimiter::default();
        let now = Instant::now();
        for _ in 0..MAX_PER_ACCOUNT {
            assert!(limiter.begin("a", "user", now).is_some());
        }
        assert!(limiter.begin("a", "user", now).is_none());
        // 別の接続元にいる本人や、同じ回線の家族は影響を受けない。
        assert!(limiter.begin("b", "user", now).is_some());
        assert!(limiter.begin("a", "family", now).is_some());
        assert!(limiter.begin("a", "user", now + WINDOW).is_some());
    }

    #[test]
    fn own_success_does_not_reset_the_client_total() {
        let limiter = LoginLimiter::default();
        let now = Instant::now();
        for i in 0..MAX_PER_CLIENT {
            let own = limiter.begin("a", "own", now).unwrap();
            limiter.succeed(own);
            assert!(limiter.begin("a", &format!("victim{i}"), now).is_some());
        }
        assert!(limiter.begin("a", "another", now).is_none());
    }

    #[test]
    fn ipv6_addresses_are_grouped_by_network() {
        let id = |ip: &str| {
            let mut headers = HeaderMap::new();
            headers.insert("fly-client-ip", ip.parse().unwrap());
            client_id(&headers)
        };
        assert_eq!(id("2001:db8:1:2::1"), id("2001:db8:1:2:ffff::9"));
        assert_ne!(id("2001:db8:1:2::1"), id("2001:db8:1:3::1"));
        assert_ne!(id("192.0.2.1"), id("192.0.2.2"));
    }
}
