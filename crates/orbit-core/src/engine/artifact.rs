//! Artifact file reader — serves artifact content from:
//! 1. Antigravity's brain directory (internal artifacts like task.md, walkthrough.md)
//! 2. User's filesystem via `find` command (generated files like .md, .swift, .rs, etc.)

use std::path::PathBuf;
use std::process::Command;

use tracing::{debug, info, warn};

/// Find an artifact file by title, optionally scoped to a conversation.
///
/// Search order:
/// 1. Brain dir (conversation-scoped if conv_id provided)
/// 2. System `find` command in ~/Documents (supports deep nesting + unicode)
pub fn find_artifact(
    title: &str,
    conversation_id: Option<&str>,
    _workspace_path: Option<&str>,
) -> Option<String> {
    info!(
        "🔍 Searching artifact: \"{}\" (conv: {:?})",
        title, conversation_id
    );

    // 1. Search brain directory (Antigravity internal artifacts)
    if let Some(content) = search_brain_dir(title, conversation_id) {
        return Some(content);
    }

    // 2. Use system `find` to locate the file anywhere under ~/Documents
    if let Some(content) = search_via_find(title) {
        return Some(content);
    }

    info!("❌ Artifact not found: \"{}\"", title);
    None
}

/// Search Antigravity's brain directory
fn search_brain_dir(title: &str, conversation_id: Option<&str>) -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    let brain_dir = PathBuf::from(&home)
        .join(".gemini")
        .join("antigravity")
        .join("brain");

    if !brain_dir.exists() {
        return None;
    }

    // Normalize for brain artifacts (ascii-style names like task.md, walkthrough.md)
    let normalized = normalize_ascii(title);

    // If we have a conversation ID, search ONLY that dir
    if let Some(conv_id) = conversation_id {
        let conv_dir = brain_dir.join(conv_id);
        if conv_dir.is_dir() {
            if let Some(content) = search_dir_exact_and_fuzzy(&conv_dir, title, &normalized) {
                return Some(content);
            }
        }
        // Don't return None here — fall through to find other locations
    }

    // Search all conversation dirs
    if let Ok(entries) = std::fs::read_dir(&brain_dir) {
        for entry in entries.flatten() {
            let conv_dir = entry.path();
            if !conv_dir.is_dir() {
                continue;
            }
            if let Some(content) = search_dir_exact_and_fuzzy(&conv_dir, title, &normalized) {
                return Some(content);
            }
        }
    }

    None
}

/// Use system `find` command to locate a file by exact name.
/// This handles deep directory nesting and unicode filenames properly.
fn search_via_find(title: &str) -> Option<String> {
    let home = std::env::var("HOME").ok()?;

    // Search in ~/Documents first (most likely location)
    let search_dirs = [
        format!("{}/Documents", home),
        format!("{}/Desktop", home),
        format!("{}/Downloads", home),
    ];

    for search_dir in &search_dirs {
        if !PathBuf::from(search_dir).is_dir() {
            continue;
        }

        info!("🔍 Searching via find in: {} for \"{}\"", search_dir, title);

        // Use `find` with exact filename match (-name)
        let output = Command::new("find")
            .arg(search_dir)
            .arg("-name")
            .arg(title)
            .arg("-type")
            .arg("f")
            .arg("-not")
            .arg("-path")
            .arg("*/node_modules/*")
            .arg("-not")
            .arg("-path")
            .arg("*/target/*")
            .arg("-not")
            .arg("-path")
            .arg("*/.git/*")
            .arg("-print")
            .arg("-quit") // Stop after first match
            .output();

        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let path = stdout.trim();
                if !path.is_empty() {
                    let file_path = PathBuf::from(path);
                    if file_path.is_file() {
                        return read_text_file(&file_path);
                    }
                }
            }
            Err(e) => {
                warn!("⚠️ find command failed: {}", e);
            }
        }
    }

    None
}

/// Search a single directory for an artifact by both exact original name and normalized name
fn search_dir_exact_and_fuzzy(
    dir: &PathBuf,
    original_title: &str,
    normalized: &str,
) -> Option<String> {
    // Try exact original title as filename
    let exact = dir.join(original_title);
    if exact.is_file() {
        return read_text_file(&exact);
    }

    // Try normalized name with extensions
    for ext in &["", ".md", ".md.resolved"] {
        let candidate = dir.join(format!("{}{}", normalized, ext));
        if candidate.exists() && candidate.is_file() {
            return read_text_file(&candidate);
        }
    }

    // Fuzzy match — file name contains normalized
    if let Ok(files) = std::fs::read_dir(dir) {
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().to_lowercase();
            let name_normalized = normalize_ascii(&name);
            if !name.ends_with(".json")
                && (name.contains(normalized) || name_normalized.contains(normalized))
            {
                if let Some(content) = read_text_file(&file.path()) {
                    return Some(content);
                }
            }
        }
    }

    None
}

/// ASCII-safe normalize for brain dir artifacts
fn normalize_ascii(title: &str) -> String {
    title
        .to_lowercase()
        .replace(' ', "_")
        .replace('-', "_")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
        .collect()
}

/// Read a text file, returning None for binary files
fn read_text_file(path: &PathBuf) -> Option<String> {
    // Skip obviously binary extensions
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let binary_exts = [
        "png", "jpg", "jpeg", "gif", "webp", "ico", "pdf", "zip", "tar", "gz", "exe", "dll",
        "dylib", "so", "o", "a", "wasm", "mp3", "mp4", "mov", "avi",
    ];
    if binary_exts.contains(&ext.to_lowercase().as_str()) {
        debug!("⏭️ Skipping binary file: {:?}", path);
        return None;
    }

    match std::fs::read_to_string(path) {
        Ok(content) => {
            info!("✅ Found artifact: {:?} ({} chars)", path, content.len());
            Some(content)
        }
        Err(e) => {
            debug!("⚠️ Could not read {:?}: {}", path, e);
            None
        }
    }
}
