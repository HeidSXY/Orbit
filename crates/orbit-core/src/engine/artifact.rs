//! Artifact file reader — serves artifact content from:
//! 1. Antigravity's brain directory (internal artifacts like task.md, walkthrough.md)
//! 2. User's workspace directory (generated files like .md, .swift, .rs, etc.)

use std::path::PathBuf;

use tracing::{debug, info};

/// Find an artifact file by title, optionally scoped to a conversation.
///
/// Search order:
/// 1. Brain dir (conversation-scoped if conv_id provided)
/// 2. Workspace directory (user's project files)
/// 3. Home directory common locations (Documents, Desktop, etc.)
pub fn find_artifact(
    title: &str,
    conversation_id: Option<&str>,
    workspace_path: Option<&str>,
) -> Option<String> {
    info!(
        "🔍 Searching artifact: \"{}\" (conv: {:?}, workspace: {:?})",
        title, conversation_id, workspace_path
    );

    // 1. Search brain directory (Antigravity internal artifacts)
    if let Some(content) = search_brain_dir(title, conversation_id) {
        return Some(content);
    }

    // 2. Search workspace directory
    if let Some(ws) = workspace_path {
        let ws_path = PathBuf::from(ws);
        if ws_path.is_dir() {
            if let Some(content) = search_workspace(&ws_path, title) {
                return Some(content);
            }
        }
    }

    // 3. Fallback: search common home directories
    if let Some(content) = search_home_dirs(title) {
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
        return None;
    }

    // Fallback: search all conversation dirs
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

/// Search a workspace directory for the file
fn search_workspace(workspace: &PathBuf, title: &str) -> Option<String> {
    info!("🔍 Searching workspace: {:?} for \"{}\"", workspace, title);

    // Try exact filename in workspace root
    let exact = workspace.join(title);
    if exact.is_file() {
        return read_text_file(&exact);
    }

    // Try common subdirectories
    for subdir in &["", "docs", "doc", "artifacts", "output", "notes", "brain"] {
        let dir = if subdir.is_empty() {
            workspace.clone()
        } else {
            workspace.join(subdir)
        };
        if !dir.is_dir() {
            continue;
        }
        if let Some(content) = find_file_in_dir(&dir, title, 2) {
            return Some(content);
        }
    }

    None
}

/// Search common home directories
fn search_home_dirs(title: &str) -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    let home = PathBuf::from(home);

    for dir_name in &["Documents", "Desktop", "Downloads"] {
        let dir = home.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        // Search up to 3 levels deep
        if let Some(content) = find_file_in_dir(&dir, title, 3) {
            return Some(content);
        }
    }

    None
}

/// Find a file by name in a directory, recursively up to max_depth
fn find_file_in_dir(dir: &PathBuf, filename: &str, max_depth: u32) -> Option<String> {
    if max_depth == 0 {
        return None;
    }

    let entries = std::fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();

            // Exact match
            if name_str == filename {
                return read_text_file(&path);
            }

            // Match without extension variations
            let title_stem = filename.strip_suffix(".md")
                .or_else(|| filename.strip_suffix(".txt"))
                .unwrap_or(filename);
            let file_stem = name_str.strip_suffix(".md")
                .or_else(|| name_str.strip_suffix(".txt"))
                .unwrap_or(&name_str);

            if file_stem == title_stem {
                return read_text_file(&path);
            }
        } else if path.is_dir() {
            let dirname = entry.file_name().to_string_lossy().to_string();
            // Skip hidden dirs and node_modules/target/etc
            if !dirname.starts_with('.')
                && dirname != "node_modules"
                && dirname != "target"
                && dirname != ".git"
            {
                subdirs.push(path);
            }
        }
    }

    // Recurse into subdirectories
    for subdir in subdirs {
        if let Some(content) = find_file_in_dir(&subdir, filename, max_depth - 1) {
            return Some(content);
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
