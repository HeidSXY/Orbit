//! Artifact file reader — serves artifact content from Antigravity's brain directory.

use std::path::PathBuf;

use tracing::{debug, info};

/// Find an artifact file by title, optionally scoped to a conversation.
///
/// If `conversation_id` is provided, searches only that conversation's dir.
/// Otherwise falls back to searching all conversation dirs.
pub fn find_artifact(title: &str, conversation_id: Option<&str>) -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    let brain_dir = PathBuf::from(&home)
        .join(".gemini")
        .join("antigravity")
        .join("brain");

    if !brain_dir.exists() {
        debug!("Brain dir not found: {:?}", brain_dir);
        return None;
    }

    // Normalize title to filename
    let normalized = title
        .to_lowercase()
        .replace(' ', "_")
        .replace('-', "_")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
        .collect::<String>();

    info!(
        "🔍 Searching artifact: \"{}\" → normalized: \"{}\" (conv: {:?})",
        title, normalized, conversation_id
    );

    // If we have a conversation ID, search ONLY that dir
    if let Some(conv_id) = conversation_id {
        let conv_dir = brain_dir.join(conv_id);
        if conv_dir.is_dir() {
            if let Some(content) = search_dir_for_artifact(&conv_dir, &normalized) {
                return Some(content);
            }
        }
        info!(
            "⚠️ Artifact not found in conversation {}, NOT falling back to global search",
            conv_id
        );
        return None;
    }

    // Fallback: search all conversation dirs
    if let Ok(entries) = std::fs::read_dir(&brain_dir) {
        for entry in entries.flatten() {
            let conv_dir = entry.path();
            if !conv_dir.is_dir() {
                continue;
            }
            if let Some(content) = search_dir_for_artifact(&conv_dir, &normalized) {
                return Some(content);
            }
        }
    }

    debug!("❌ Artifact not found: \"{}\"", title);
    None
}

/// Search a single conversation directory for an artifact by normalized name.
fn search_dir_for_artifact(dir: &PathBuf, normalized: &str) -> Option<String> {
    // Try exact match first
    for ext in &["", ".md", ".md.resolved"] {
        let candidate = dir.join(format!("{}{}", normalized, ext));
        if candidate.exists() && candidate.is_file() {
            if let Ok(content) = std::fs::read_to_string(&candidate) {
                info!(
                    "✅ Found artifact: {:?} ({} chars)",
                    candidate,
                    content.len()
                );
                return Some(content);
            }
        }
    }

    // Try fuzzy match
    if let Ok(files) = std::fs::read_dir(dir) {
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().to_lowercase();
            if name.contains(normalized) && !name.ends_with(".json") {
                if let Ok(content) = std::fs::read_to_string(file.path()) {
                    info!(
                        "✅ Found artifact (fuzzy): {:?} ({} chars)",
                        file.path(),
                        content.len()
                    );
                    return Some(content);
                }
            }
        }
    }

    None
}
