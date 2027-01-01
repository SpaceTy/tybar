use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde::Deserialize;

pub const DEFAULT_QUERY_LIMIT: usize = 20;

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub identifier: String,
    pub name: String,
    pub subtext: String,
    pub icon_path: Option<PathBuf>,
    pub provider: String,
    pub action: String,
}

#[derive(Deserialize)]
struct ElephantLine {
    item: Option<ElephantItem>,
}

#[derive(Deserialize)]
struct ElephantItem {
    identifier: String,
    text: String,
    #[serde(default)]
    subtext: String,
    #[serde(default)]
    icon: String,
    provider: String,
    #[serde(default)]
    actions: Vec<String>,
}

pub fn query_applications(query: &str, limit: usize) -> Vec<AppEntry> {
    // Match Walker's providers: empty queries show apps only; non-empty queries
    // include both apps and calculator/conversions.
    let providers = if query.trim().is_empty() {
        "desktopapplications"
    } else {
        "desktopapplications,calc"
    };
    let sanitized = query.replace(';', " ");
    let arg = format!("{providers};{sanitized};{limit}");

    let Ok(output) = Command::new("elephant")
        .args(["query", "--json", &arg])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };

    if !output.status.success() {
        return Vec::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut apps = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<ElephantLine>(line) {
            if let Some(item) = parsed.item {
                let action = item
                    .actions
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "start".to_string());
                let icon_path = if item.icon.is_empty() {
                    None
                } else {
                    crate::tray::resolve_icon_path(&item.icon, "")
                };
                apps.push(AppEntry {
                    identifier: item.identifier,
                    name: item.text,
                    subtext: item.subtext,
                    icon_path,
                    provider: item.provider,
                    action,
                });
            }
        }
    }

    apps
}

pub fn load_applications() -> Vec<AppEntry> {
    query_applications("", DEFAULT_QUERY_LIMIT)
}

pub fn launch_application(app: &AppEntry, query: &str) {
    let sanitized = query.replace(';', " ");
    let arg = format!(
        "{};{};{};{};",
        app.provider, app.identifier, app.action, sanitized
    );
    let _ = Command::new("elephant")
        .args(["activate", &arg])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn portal_apps(ids: Vec<String>) -> Vec<std::sync::Arc<AppEntry>> {
    ids.into_iter()
        .map(|identifier| {
            std::sync::Arc::new(AppEntry {
                name: identifier.clone(),
                identifier,
                subtext: String::new(),
                icon_path: None,
                provider: String::new(),
                action: String::new(),
            })
        })
        .collect()
}
