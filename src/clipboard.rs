use std::process::{Command, Stdio};

use serde::Deserialize;

pub const DEFAULT_CLIPBOARD_LIMIT: usize = 50;

#[derive(Clone, Debug)]
pub struct ClipboardEntry {
    pub identifier: String,
    pub text: String,
    pub subtext: String,
    pub preview: String,
    pub preview_type: String,
    pub provider: String,
    pub actions: Vec<String>,
}

#[derive(Deserialize)]
struct ElephantLine {
    item: Option<ElephantItem>,
}

#[derive(Deserialize)]
struct ElephantItem {
    identifier: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    subtext: String,
    #[serde(default)]
    preview: String,
    #[serde(default)]
    preview_type: String,
    #[serde(default = "default_provider")]
    provider: String,
    #[serde(default)]
    actions: Vec<String>,
}

fn default_provider() -> String {
    "clipboard".to_string()
}

/// Query elephant's clipboard provider using the same CLI protocol as the launcher.
pub fn query_clipboard(query: &str, limit: usize) -> Vec<ClipboardEntry> {
    let sanitized = query.replace(';', " ");
    let arg = format!("clipboard;{sanitized};{limit}");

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
    let mut entries = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<ElephantLine>(line) {
            if let Some(item) = parsed.item {
                entries.push(ClipboardEntry {
                    identifier: item.identifier,
                    text: item.text,
                    subtext: item.subtext,
                    preview: item.preview,
                    preview_type: item.preview_type,
                    provider: item.provider,
                    actions: item.actions,
                });
            }
        }
    }

    entries
}

/// Activate an elephant clipboard action (`"copy"`, `"remove"`, `"pin"`, etc.).
pub fn activate_clipboard_action(entry: &ClipboardEntry, action: &str, query: &str) {
    let sanitized = query.replace(';', " ");
    let arg = format!(
        "{};{};{};{};",
        entry.provider, entry.identifier, action, sanitized
    );
    let _ = Command::new("elephant")
        .args(["activate", &arg])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Copy a clipboard entry via elephant (`copy` action).
pub fn copy_entry(entry: &ClipboardEntry, query: &str) {
    let action = if entry.actions.iter().any(|a| a == "copy") {
        "copy"
    } else {
        entry.actions.first().map(|s| s.as_str()).unwrap_or("copy")
    };
    activate_clipboard_action(entry, action, query);
}

/// Remove a clipboard entry via elephant (`remove` action).
pub fn remove_entry(entry: &ClipboardEntry, query: &str) {
    activate_clipboard_action(entry, "remove", query);
}
