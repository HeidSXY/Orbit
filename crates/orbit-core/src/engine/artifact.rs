//! Artifact file reader — serves artifact content from Antigravity's brain directory.

use std::path::PathBuf;

use tracing::{debug, info};

/// Find an artifact file by title in Antigravity's brain directory.
///
/// Searches `~/.gemini/antigravity/brain/*/` for files matching the title.
/// Returns the content of the first match.
pub fn find_artifact(title: &str) -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    let brain_dir = PathBuf::from(&home)
        .join(".gemini")
        .join("antigravity")
        .join("brain");

    if !brain_dir.exists() {
        debug!("Brain dir not found: {:?}", brain_dir);
        return None;
    }

    // Normalize title to filename: "Lobsterai Requirements Analysis" → "lobsterai_requirements_analysis"
    let normalized = title
        .to_lowercase()
        .replace(' ', "_")
        .replace('-', "_")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
        .collect::<String>();

    info!("🔍 Searching artifact: \"{}\" → normalized: \"{}\"", title, normalized);

    // Search all conversation dirs
    if let Ok(entries) = std::fs::read_dir(&brain_dir) {
        for entry in entries.flatten() {
            let conv_dir = entry.path();
            if !conv_dir.is_dir() {
                continue;
            }

            // Try exact match first
            for ext in &["", ".md", ".md.resolved"] {
                let candidate = conv_dir.join(format!("{}{}", normalized, ext));
                if candidate.exists() && candidate.is_file() {
                    if let Ok(content) = std::fs::read_to_string(&candidate) {
                        info!("✅ Found artifact: {:?} ({} chars)", candidate, content.len());
                        return Some(content);
                    }
                }
            }

            // Try fuzzy match: list files and find best match
            if let Ok(files) = std::fs::read_dir(&conv_dir) {
                for file in files.flatten() {
                    let name = file.file_name().to_string_lossy().to_lowercase();
                    if name.contains(&normalized) && !name.ends_with(".json") {
                        if let Ok(content) = std::fs::read_to_string(file.path()) {
                            info!("✅ Found artifact (fuzzy): {:?} ({} chars)", file.path(), content.len());
                            return Some(content);
                        }
                    }
                }
            }
        }
    }

    debug!("❌ Artifact not found: \"{}\"", title);
    None
}
