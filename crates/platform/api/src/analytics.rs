//! Traffic analytics with bounded label sets and no stored addresses.
//!
//! - `client_family` maps a User-Agent onto a fixed list, so a client cannot
//!   create new metric series by sending an unusual header.
//! - `UniqueClients` counts distinct clients per UTC day from keyed hashes of
//!   their IPs; the key is random per process and per day, so the hashes cannot
//!   be linked across days or reversed by a dictionary of addresses.

use std::collections::HashSet;
use std::hash::BuildHasher;
use std::net::IpAddr;
use std::sync::Mutex;

/// The client families a User-Agent is sorted into.
pub const FAMILIES: &[&str] = &[
    "claude",
    "openai",
    "cursor",
    "perplexity",
    "google",
    "mcp-client",
    "x402-client",
    "agent-framework",
    "python",
    "node",
    "go",
    "rust",
    "curl",
    "browser",
    "bot",
    "none",
    "other",
];

/// Sort a User-Agent into one of [`FAMILIES`].
#[must_use]
pub fn client_family(user_agent: Option<&str>) -> &'static str {
    let Some(ua) = user_agent.map(str::trim).filter(|u| !u.is_empty()) else {
        return "none";
    };
    let ua = ua.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| ua.contains(n));
    // Most specific first: agent products, then protocols, then runtimes.
    if has(&["claude", "anthropic"]) {
        "claude"
    } else if has(&["openai", "chatgpt", "gptbot", "oai-searchbot", "codex"]) {
        "openai"
    } else if has(&["cursor"]) {
        "cursor"
    } else if has(&["perplexity"]) {
        "perplexity"
    } else if has(&["gemini", "google-extended", "googlebot", "google-agent"]) {
        "google"
    } else if has(&["x402"]) {
        "x402-client"
    } else if has(&["mcp"]) {
        "mcp-client"
    } else if has(&[
        "langchain",
        "llamaindex",
        "crewai",
        "autogen",
        "agentkit",
        "eliza",
    ]) {
        "agent-framework"
    } else if has(&["python", "httpx", "aiohttp", "urllib"]) {
        "python"
    } else if has(&["node", "undici", "axios", "deno", "bun/"]) {
        "node"
    } else if has(&["go-http-client"]) {
        "go"
    } else if has(&["reqwest", "hyper/", "ureq"]) {
        "rust"
    } else if ua.starts_with("curl/") || ua.starts_with("wget/") || has(&["httpie"]) {
        "curl"
    } else if has(&["bot", "crawler", "spider", "slurp"]) {
        "bot"
    } else if ua.starts_with("mozilla/") {
        "browser"
    } else {
        "other"
    }
}

/// Distinct clients in the current UTC day.
pub struct UniqueClients {
    inner: Mutex<Day>,
    cap: usize,
}

struct Day {
    day: u64,
    hasher: std::collections::hash_map::RandomState,
    seen: HashSet<u64>,
}

impl Default for UniqueClients {
    fn default() -> Self {
        Self::new(200_000)
    }
}

impl UniqueClients {
    /// Count at most `cap` distinct clients a day (about 8 bytes each).
    #[must_use]
    pub fn new(cap: usize) -> Self {
        Self {
            inner: Mutex::new(Day {
                day: u64::MAX,
                hasher: std::collections::hash_map::RandomState::new(),
                seen: HashSet::new(),
            }),
            cap,
        }
    }

    /// Record `ip` on UTC day `day`; returns the day's distinct count.
    pub fn record(&self, ip: IpAddr, day: u64) -> usize {
        let mut d = self.inner.lock().expect("unique clients lock");
        if d.day != day {
            d.day = day;
            d.hasher = std::collections::hash_map::RandomState::new();
            d.seen.clear();
        }
        let k = d.hasher.hash_one(ip);
        if d.seen.len() < self.cap {
            d.seen.insert(k);
        }
        d.seen.len()
    }
}

/// The current UTC day number.
#[must_use]
pub fn utc_day() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400)
}

/// Latency buckets in seconds: cheap reads to full trace analyses.
pub const LATENCY_BUCKETS: &[f64] = &[0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 120.0];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agents_fall_into_fixed_families() {
        let cases = [
            (Some("Claude-User/1.0 (+https://anthropic.com)"), "claude"),
            (Some("claude-code/2.1.0"), "claude"),
            (Some("Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; ChatGPT-User/1.0)"), "openai"),
            (Some("Cursor/1.2"), "cursor"),
            (Some("mcp-remote/0.1"), "mcp-client"),
            (Some("x402-fetch/2.34"), "x402-client"),
            (Some("python-httpx/0.28"), "python"),
            (Some("node"), "node"),
            (Some("Go-http-client/2.0"), "go"),
            (Some("curl/8.7.1"), "curl"),
            (Some("Mozilla/5.0 (Macintosh) Safari/605"), "browser"),
            (Some("SomeCrawler/1"), "bot"),
            (Some(""), "none"),
            (None, "none"),
            (Some("\"}evil{label=\""), "other"),
        ];
        for (ua, want) in cases {
            let got = client_family(ua);
            assert_eq!(got, want, "{ua:?}");
            assert!(FAMILIES.contains(&got));
        }
    }

    #[test]
    fn unique_clients_reset_daily_and_are_capped() {
        let u = UniqueClients::new(2);
        let a: IpAddr = "1.1.1.1".parse().unwrap();
        let b: IpAddr = "2.2.2.2".parse().unwrap();
        let c: IpAddr = "3.3.3.3".parse().unwrap();
        assert_eq!(u.record(a, 1), 1);
        assert_eq!(u.record(a, 1), 1);
        assert_eq!(u.record(b, 1), 2);
        assert_eq!(u.record(c, 1), 2, "capped");
        assert_eq!(u.record(a, 2), 1, "new day starts empty");
    }
}
