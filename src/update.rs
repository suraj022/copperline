//! Whether a newer release is out. One request to GitHub for the latest
//! release's number; nothing about the person or their designs is sent.

use serde_json::{json, Value};
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/suraj022/copperline/releases/latest";
/// Where new versions are downloaded from. The address is fixed here, never
/// taken from a reply.
pub const PAGE: &str = "https://github.com/suraj022/copperline/releases/latest";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// "v1.2.3" as numbers that can be compared.
fn numbers(v: &str) -> Option<[u64; 3]> {
    let mut parts = v.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let out = [parts.next()??, parts.next()??, parts.next().unwrap_or(Some(0))?];
    parts.next().is_none().then_some(out)
}

pub fn newer(latest: &str, current: &str) -> bool {
    matches!((numbers(latest), numbers(current)), (Some(l), Some(c)) if l > c)
}

pub fn check() -> Result<Value, String> {
    let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build();
    let agent: ureq::Agent = config.into();
    let failed = |e: ureq::Error| format!("Could not check for a newer version: {e}");
    let mut reply = agent
        .get(LATEST)
        .header("User-Agent", "generic-client")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(failed)?;
    let text = reply.body_mut().read_to_string().map_err(failed)?;
    let release: Value = serde_json::from_str(&text).map_err(|e| format!("Could not check for a newer version: {e}"))?;
    let tag = release["tag_name"].as_str().filter(|t| numbers(t).is_some()).ok_or("Could not check for a newer version: no release was named")?;
    Ok(json!({"latest": tag.trim_start_matches('v'), "newer": newer(tag, VERSION)}))
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(newer("v0.4.0", "0.3.0"));
        assert!(newer("v0.10.0", "0.9.9"));
        assert!(newer("1.0", "0.3.0"));
        assert!(!newer("v0.3.0", "0.3.0"));
        assert!(!newer("v0.2.0", "0.3.0"));
        assert!(!newer("nightly", "0.3.0"));
    }
}
