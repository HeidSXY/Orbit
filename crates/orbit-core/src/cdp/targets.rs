use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use crate::Result;

/// Information about a CDP target (a page/tab in Antigravity)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetInfo {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(rename = "type")]
    pub target_type: String,
    #[serde(default)]
    pub web_socket_debugger_url: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub dev_tools_frontend_url: Option<String>,
}

impl TargetInfo {
    /// Check if this target looks like an Antigravity workbench page
    pub fn is_antigravity_workbench(&self) -> bool {
        self.target_type == "page"
            && (self.url.contains("workbench.html")
                || self.url.contains("jetski-agent")
                || self.title.contains("Antigravity"))
    }

    /// Extract project name from the title (format: "ProjectName — Antigravity")
    pub fn project_name(&self) -> Option<String> {
        if self.title.contains(" — ") {
            Some(
                self.title
                    .split(" — ")
                    .next()
                    .unwrap_or(&self.title)
                    .trim()
                    .to_string(),
            )
        } else if self.title.contains(" - ") {
            Some(
                self.title
                    .split(" - ")
                    .next()
                    .unwrap_or(&self.title)
                    .trim()
                    .to_string(),
            )
        } else {
            None
        }
    }
}

/// M2 fix: Reuse a single reqwest::Client across calls
fn http_client() -> &'static reqwest::Client {
    use std::sync::OnceLock;
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("Failed to create HTTP client")
    })
}

/// Discover all CDP targets on the given port
pub async fn discover_targets(host: &str, port: u16) -> Result<Vec<TargetInfo>> {
    let url = format!("http://{}:{}/json", host, port);
    // L3 fix: use debug! instead of info! to avoid log spam during polling
    debug!("🔍 Discovering CDP targets at {}", url);

    let response = http_client().get(&url).send().await?;
    let targets: Vec<TargetInfo> = response.json().await?;

    debug!("Found {} total targets", targets.len());

    let workbench_count = targets
        .iter()
        .filter(|t| t.is_antigravity_workbench())
        .count();

    if workbench_count > 0 {
        info!("🪐 Found {} Antigravity window(s)", workbench_count);
    } else {
        warn!(
            "⚠️ No Antigravity workbench targets found among {} targets",
            targets.len()
        );
    }

    Ok(targets)
}

/// Get CDP version info
pub async fn get_version_info(host: &str, port: u16) -> Result<serde_json::Value> {
    let url = format!("http://{}:{}/json/version", host, port);
    let response = http_client().get(&url).send().await?;
    let info: serde_json::Value = response.json().await?;
    Ok(info)
}

/// Check if a CDP endpoint is reachable
pub async fn is_cdp_available(host: &str, port: u16) -> bool {
    let url = format!("http://{}:{}/json/version", host, port);
    http_client().get(&url).send().await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_antigravity_workbench() {
        let t = TargetInfo {
            id: "1".into(),
            title: "MyProject — Antigravity".into(),
            url: "https://workbench.html".into(),
            target_type: "page".into(),
            web_socket_debugger_url: None,
            description: String::new(),
            dev_tools_frontend_url: None,
        };
        assert!(t.is_antigravity_workbench());
    }

    #[test]
    fn test_project_name_em_dash() {
        let t = TargetInfo {
            id: "1".into(),
            title: "MyProject — Antigravity".into(),
            url: String::new(),
            target_type: "page".into(),
            web_socket_debugger_url: None,
            description: String::new(),
            dev_tools_frontend_url: None,
        };
        assert_eq!(t.project_name(), Some("MyProject".into()));
    }

    #[test]
    fn test_project_name_hyphen() {
        let t = TargetInfo {
            id: "1".into(),
            title: "Another - Antigravity".into(),
            url: String::new(),
            target_type: "page".into(),
            web_socket_debugger_url: None,
            description: String::new(),
            dev_tools_frontend_url: None,
        };
        assert_eq!(t.project_name(), Some("Another".into()));
    }

    #[test]
    fn test_project_name_no_separator() {
        let t = TargetInfo {
            id: "1".into(),
            title: "JustATitle".into(),
            url: String::new(),
            target_type: "page".into(),
            web_socket_debugger_url: None,
            description: String::new(),
            dev_tools_frontend_url: None,
        };
        assert_eq!(t.project_name(), None);
    }

    #[test]
    fn test_not_workbench() {
        let t = TargetInfo {
            id: "1".into(),
            title: "DevTools".into(),
            url: "chrome-devtools://".into(),
            target_type: "other".into(),
            web_socket_debugger_url: None,
            description: String::new(),
            dev_tools_frontend_url: None,
        };
        assert!(!t.is_antigravity_workbench());
    }
}
