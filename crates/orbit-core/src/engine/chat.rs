//! Chat extraction engine — reads rendered content from Antigravity's chat panel.
//!
//! Strategy: Evaluate JS in the main page context via CDP.
//!
//! Three types of content in the chat container:
//!   1. Empty placeholders (virtualised history) → skip
//!   2. Completed AI replies (has .notify-user-container) → use its innerHTML directly
//!   3. Working-in-progress (no .notify-user-container) → extract plain text + status

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use crate::cdp::CdpConnection;
use crate::Result;

// ─── Data Structures ────────────────────────────────────────────────────────

/// A single chat turn extracted from Antigravity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatTurn {
    pub index: usize,
    /// "user" | "assistant"
    pub role: String,
    /// "done" | "generating" | "thinking" | "working"
    pub status: String,
    /// HTML content (rich for notify-container, plain `<p>` for others)
    pub html: String,
    /// Plain text summary (first 500 chars)
    pub text_preview: String,
    /// Whether this turn is actively streaming
    pub streaming: bool,
}

/// Snapshot of the entire visible chat state
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatSnapshot {
    pub turns: Vec<ChatTurn>,
    /// Hash of all turns for quick comparison
    pub content_hash: u64,
}

// ─── JS Extraction ──────────────────────────────────────────────────────────

const EXTRACT_CHAT_JS: &str = r#"
(function() {
    // ── Step 1: Find the chat container ──
    var container = null;
    var allDivs = document.querySelectorAll('div');
    for (var i = 0; i < allDivs.length; i++) {
        var cls = (allDivs[i].className || '').toString();
        if (cls.indexOf('relative') >= 0 &&
            cls.indexOf('flex-col') >= 0 &&
            cls.indexOf('gap-y-3') >= 0 &&
            cls.indexOf('px-4') >= 0) {
            if ((allDivs[i].innerText || '').length > 5) {
                container = allDivs[i];
                break;
            }
        }
    }
    if (!container) {
        return JSON.stringify({ found: false, reason: 'no_container' });
    }

    // ── Step 2: Extract turns ──
    var turns = [];
    var children = container.children;

    for (var ci = 0; ci < children.length; ci++) {
        var child = children[ci];
        var text = (child.innerText || '').trim();

        // Skip empty placeholders
        if (text.length < 5) continue;

        // Skip garbage content (CSS, style definitions)
        if (isGarbage(text)) continue;

        var notifyEl = child.querySelector('.notify-user-container');

        if (notifyEl) {
            // ── COMPLETED AI REPLY ──
            // Check for user message before the notify container
            var userText = getTextBefore(child, notifyEl);
            if (userText && userText.length > 1) {
                turns.push({
                    index: turns.length,
                    role: 'user',
                    status: 'done',
                    html: textToHTML(userText),
                    text_preview: userText.substring(0, 500),
                    streaming: false,
                });
            }

            // Extract the notify container's HTML with minimal cleanup
            turns.push({
                index: turns.length,
                role: 'assistant',
                status: 'done',
                html: minClean(notifyEl),
                text_preview: (notifyEl.innerText || '').substring(0, 500).trim(),
                streaming: false,
            });

        } else {
            // ── WORKING STATE or TEXT-ONLY ──
            var classified = classifyContent(text);
            turns.push({
                index: turns.length,
                role: classified.role,
                status: classified.status,
                html: classified.html,
                text_preview: classified.preview,
                streaming: classified.streaming,
            });
        }
    }

    return JSON.stringify({ found: true, turns: turns });

    // ── isGarbage: filter out CSS, style blocks, etc. ──
    function isGarbage(text) {
        if (/^\s*\/\*/.test(text)) return true;
        if (/^\s*@media/.test(text)) return true;
        if (/^\s*\.\w+[\s{]/.test(text) && text.indexOf('{') < 50) return true;
        if (text.indexOf('--color-') >= 0 && text.indexOf('{') >= 0 && text.indexOf('}') >= 0) return true;
        if (/^\s*\w+\s*\{[^}]*\}\s*$/.test(text.substring(0, 200))) return true;
        return false;
    }

    // ── classifyContent: determine role and status from text ──
    function classifyContent(text) {
        // "Generating.." at the end
        var genMatch = text.match(/^([\s\S]*?)(?:\n\s*|\s*)Generating\.{0,3}\s*$/);
        if (genMatch) {
            var userMsg = genMatch[1].trim();
            return {
                role: 'assistant', status: 'generating', streaming: true,
                html: userMsg ? textToHTML(userMsg) : '',
                preview: userMsg || 'Generating...',
            };
        }

        // "Thinking.." at the end
        var thinkMatch = text.match(/^([\s\S]*?)(?:\n\s*|\s*)Think(?:ing\.{0,3}|ing)\s*$/);
        if (thinkMatch) {
            var um = thinkMatch[1].trim();
            return {
                role: 'assistant', status: 'thinking', streaming: true,
                html: um ? textToHTML(um) : '',
                preview: um || 'Thinking...',
            };
        }

        // Starts with "Thought for" — AI completed or actively working
        if (/^Thought for\s/.test(text)) {
            // Long text = done (completed response without notify container)
            if (text.length > 500) {
                return {
                    role: 'assistant', status: 'done', streaming: false,
                    html: textToHTML(text.substring(0, 3000)),
                    preview: text.substring(0, 500),
                };
            }
            // Short text = still working
            return {
                role: 'assistant', status: 'working', streaming: true,
                html: textToHTML(text),
                preview: text.substring(0, 200),
            };
        }

        // Short text without indicators → likely user message
        if (text.length < 300) {
            return {
                role: 'user', status: 'done', streaming: false,
                html: textToHTML(text),
                preview: text.substring(0, 500),
            };
        }

        // Long text without indicators → assistant content (text-only fallback)
        return {
            role: 'assistant', status: 'done', streaming: false,
            html: textToHTML(text.substring(0, 2000)),
            preview: text.substring(0, 500),
        };
    }

    // ── getTextBefore: extract user text before notify container ──
    function getTextBefore(parent, notifyEl) {
        var walker = document.createTreeWalker(parent, NodeFilter.SHOW_TEXT, null);
        var result = '';
        while (walker.nextNode()) {
            if (notifyEl.contains(walker.currentNode)) break;
            var t = walker.currentNode.textContent.trim();
            if (t.length > 0) result += t + ' ';
        }
        return result.trim();
    }

    // ── minClean: minimal cleanup of notify container HTML ──
    function minClean(el) {
        var clone = el.cloneNode(true);

        // Remove SVGs (icons, spinners)
        var svgs = clone.querySelectorAll('svg');
        for (var i = svgs.length - 1; i >= 0; i--) svgs[i].remove();

        // Remove feedback buttons (Good/Bad/Copy etc.)
        var btns = clone.querySelectorAll('button');
        for (var i = btns.length - 1; i >= 0; i--) {
            var t = (btns[i].innerText || '').trim();
            if (t.length < 30 || /^(Good|Bad|Copy|Retry|Accept|Reject|Undo|Cancel|Always)/.test(t)) {
                btns[i].remove();
            }
        }

        return clone.innerHTML;
    }

    // ── textToHTML: convert plain text to paragraph HTML ──
    function textToHTML(text) {
        var escaped = text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
        var paragraphs = escaped.split(/\n\n+/);
        return paragraphs.map(function(p) {
            var trimmed = p.trim();
            if (!trimmed) return '';
            return '<p>' + trimmed.replace(/\n/g, '<br>') + '</p>';
        }).filter(function(p) { return p; }).join('\n');
    }
})()
"#;

// ─── Rust Extraction Logic ──────────────────────────────────────────────────

/// Extract chat snapshot from Antigravity via CDP
pub async fn extract_chat(cdp: &Arc<CdpConnection>) -> Result<ChatSnapshot> {
    let result = cdp.evaluate(EXTRACT_CHAT_JS).await?;
    let json_str = result.as_str().unwrap_or("{}");

    let parsed: serde_json::Value =
        serde_json::from_str(json_str).unwrap_or(serde_json::json!({"found": false}));

    if !parsed.get("found").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Ok(ChatSnapshot {
            turns: vec![],
            content_hash: 0,
        });
    }

    let js_turns = parsed
        .get("turns")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut turns = Vec::new();
    for jt in &js_turns {
        let role = jt.get("role").and_then(|v| v.as_str()).unwrap_or("assistant").to_string();
        let status = jt.get("status").and_then(|v| v.as_str()).unwrap_or("done").to_string();
        let html = jt.get("html").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let text_preview = jt.get("text_preview").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let streaming = jt.get("streaming").and_then(|v| v.as_bool()).unwrap_or(false);

        // Skip turns with no content at all
        if html.is_empty() && text_preview.is_empty() {
            continue;
        }

        turns.push(ChatTurn {
            index: turns.len(),
            role,
            status,
            html,
            text_preview,
            streaming,
        });
    }

    // Compute content hash from all text_previews
    let hash = {
        let mut h: u64 = 5381;
        for t in &turns {
            for b in t.text_preview.as_bytes() {
                h = h.wrapping_mul(33).wrapping_add(*b as u64);
            }
            h = h.wrapping_mul(33).wrapping_add(0xFF); // separator
        }
        // Mix in turn count
        h ^= (turns.len() as u64).wrapping_mul(0x517cc1b727220a95);
        h
    };

    let has_streaming = turns.iter().any(|t| t.streaming);
    if has_streaming {
        info!("📄 Chat: {} turns ({} streaming)", turns.len(), turns.iter().filter(|t| t.streaming).count());
    } else {
        debug!("📄 Chat: {} turns", turns.len());
    }

    Ok(ChatSnapshot {
        turns,
        content_hash: hash,
    })
}
