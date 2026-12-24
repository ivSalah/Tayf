use serde::Deserialize;
use std::time::Duration;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// GitHub `owner/repo` slug used by the opt-in Update Checker in Settings -> General.
pub const GITHUB_REPO: &str = "tayf-app/tayf";

#[derive(Debug, Clone)]
pub enum UpdateCheckResult {
    UpToDate {
        current: String,
    },
    UpdateAvailable {
        latest: String,
        release_url: String,
    },
    Error(String),
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
}

/// Parses `"v0.5.0"` or `"0.5.0-beta.1"` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let clean = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

fn is_safe_github_release_url(url: &str) -> bool {
    url.starts_with("https://github.com/") && !url.bytes().any(|b| b < 0x20 || b == 0x7F)
}

/// Opt-in GitHub Releases update check (ONLY called when the user clicks "Check for updates").
/// Never runs automatically in the background and respects a strict 8-second timeout.
pub fn check_github_update() -> UpdateCheckResult {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(8))
        .user_agent(&format!("Tayf/{APP_VERSION} (Windows)"))
        .build();

    let resp = match agent
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => {
            return UpdateCheckResult::UpToDate {
                current: APP_VERSION.to_string(),
            };
        }
        Err(ureq::Error::Status(403, _)) => {
            return UpdateCheckResult::Error("GitHub rate limit reached. Try again later.".into());
        }
        Err(ureq::Error::Status(code, _)) => {
            return UpdateCheckResult::Error(format!("GitHub returned HTTP {code}."));
        }
        Err(_) => {
            return UpdateCheckResult::Error("Could not reach GitHub. Check your internet connection.".into());
        }
    };

    let parsed: GitHubRelease = match resp.into_json() {
        Ok(v) => v,
        Err(_) => return UpdateCheckResult::Error("Could not read GitHub release response.".into()),
    };

    let latest = parsed.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    if is_newer_version(APP_VERSION, &latest) && is_safe_github_release_url(&parsed.html_url) {
        UpdateCheckResult::UpdateAvailable {
            latest,
            release_url: parsed.html_url,
        }
    } else {
        UpdateCheckResult::UpToDate {
            current: APP_VERSION.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_tags_and_prereleases() {
        assert_eq!(parse_semver("v0.5.0"), Some((0, 5, 0)));
        assert_eq!(parse_semver("0.6.1-rc1"), Some((0, 6, 1)));
        assert!(is_newer_version("0.5.0", "v0.5.1"));
        assert!(is_newer_version("0.5.0", "0.6.0"));
        assert!(is_newer_version("0.5.0", "1.0.0"));
        assert!(!is_newer_version("0.5.0", "v0.5.0"));
        assert!(!is_newer_version("0.5.0", "0.4.9"));
        assert!(is_safe_github_release_url("https://github.com/tayf-app/tayf/releases/tag/v0.5.0"));
        assert!(!is_safe_github_release_url("http://evil.com/x"));
    }
}
