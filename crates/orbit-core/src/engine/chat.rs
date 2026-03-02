//! Chat extraction — v5: smart fallback with turn separation.
//!
//! 1. Search all runtime contexts for .notify-user-container (best quality)
//! 2. Fallback: Tailwind container → only take LAST turn, split user/thinking/response

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use crate::cdp::CdpConnection;
use crate::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedResponse {
    pub html: String,
    pub text_preview: String,
    pub text_length: usize,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatStatus {
    pub has_completed: bool,
    pub latest_response: Option<CompletedResponse>,
    pub notify_count: usize,
}

/// JS extraction: notify-first, then smart tailwind fallback
const EXTRACT_JS: &str = r#"
(function() {
    // ═══ PRIMARY: .notify-user-container ═══
    var containers = document.querySelectorAll('.notify-user-container');
    if (containers.length > 0) {
        var last = containers[containers.length - 1];
        var clone = last.cloneNode(true);
        clone.querySelectorAll('svg').forEach(function(s) { s.remove(); });
        clone.querySelectorAll('style').forEach(function(s) { s.remove(); });
        
        // Process buttons: preserve Open/Proceed, remove others (Good/Bad)
        var artifactTitles = [];
        clone.querySelectorAll('button').forEach(function(b) {
            var txt = (b.innerText || '').trim();
            if (txt === 'Open') {
                // Find artifact title: sibling span with file name
                var card = b.closest('[class*="rounded-md"]');
                if (card) {
                    var spans = card.querySelectorAll('span');
                    for (var si = 0; si < spans.length; si++) {
                        var st = (spans[si].innerText || '').trim();
                        if (st.length > 3 && st !== 'Open' && st !== 'Proceed') {
                            artifactTitles.push(st);
                            break;
                        }
                    }
                }
                b.setAttribute('data-orbit-action', 'open-artifact');
                b.setAttribute('data-artifact-title', artifactTitles[artifactTitles.length - 1] || '');
            } else if (txt === 'Proceed') {
                b.setAttribute('data-orbit-action', 'proceed');
            } else {
                b.remove(); // Remove Good/Bad/other buttons
            }
        });
        
        var text = (clone.innerText || '').trim();
        var isCss = /^\s*(@keyframes|@media|\/\*|\.[\w-]+\s*\{|--[\w-]+:)/m.test(text);
        if (!isCss && text.length > 2) {
            return JSON.stringify({
                has_completed: true,
                source: 'notify',
                notify_count: containers.length,
                html: clone.innerHTML,
                text_preview: text.substring(0, 500),
                text_length: text.length,
                artifact_titles: artifactTitles,
            });
        }
        // Debug: log why NOTIFY was skipped
        if (isCss || text.length <= 2) {
            return JSON.stringify({
                has_completed: false,
                source: 'notify_rejected',
                text_preview: isCss ? 'css_content' : 'too_short',
                html: text.substring(0, 200),
                text_length: text.length,
            });
        }
    }

    // ═══ FALLBACK: Tailwind container — LAST TURN ONLY ═══
    var allDivs = document.querySelectorAll('div');
    var container = null;
    for (var i = 0; i < allDivs.length; i++) {
        var cls = (allDivs[i].className || '').toString();
        if (cls.indexOf('relative') >= 0 && cls.indexOf('flex-col') >= 0 &&
            cls.indexOf('gap-y-3') >= 0 && cls.indexOf('px-4') >= 0) {
            if ((allDivs[i].innerText || '').length > 5) {
                container = allDivs[i];
                break;
            }
        }
    }

    if (!container) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    // Find the LAST meaningful child (= most recent turn)
    var children = container.children;
    var lastChild = null;
    for (var ci = children.length - 1; ci >= 0; ci--) {
        var text = (children[ci].innerText || '').trim();
        if (text.length < 3) continue;
        // Skip CSS garbage
        if (/^\s*\/\*/.test(text) || text.indexOf('--color-') >= 0) continue;
        // Skip pure feedback
        if (/^(Good|Bad)\s*$/i.test(text) || text === 'Good\nBad') continue;
        lastChild = children[ci];
        break;
    }

    if (!lastChild) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    // Now parse the last child's text into 3 zones:
    // ZONE 1: before "Thought for" → user message (SKIP)
    // ZONE 2: "Thought for" + reasoning lines → thinking (COLLAPSE)
    // ZONE 3: everything after reasoning stops → AI response (SHOW)
    var fullText = (lastChild.innerText || '').trim();

    // Remove trailing Good/Bad
    fullText = fullText.replace(/\n\s*(Good|Bad)\s*$/gm, '');
    fullText = fullText.replace(/\s+(Good|Bad)\s*$/gm, '');
    fullText = fullText.trim();

    var lines = fullText.split('\n');

    var userLines = [];
    var thinkHeader = '';
    var thinkLines = [];
    var responseLines = [];
    var zone = 'user'; // user → thinking → response

    for (var li = 0; li < lines.length; li++) {
        var line = lines[li];
        var trimmed = line.trim();

        if (zone === 'user') {
            // Detect "Thought for Xs" header → switch to thinking
            if (/^Thought for /i.test(trimmed)) {
                thinkHeader = trimmed;
                zone = 'thinking';
                continue;
            }
            userLines.push(line);
            continue;
        }

        if (zone === 'thinking') {
            // Check if this line is still reasoning
            var isReasoning =
                /^(The user|I should|Let me|From a|I'm seeing|Beyond those|Now I should|Looking at)/i.test(trimmed) ||
                /^(What users|What's low|What differentiates|What creates)/i.test(trimmed) ||
                /^(I need to|This is a|No need|I can see|Let's think|Hmm|Actually|So )/i.test(trimmed) ||
                /^[-*•]\s/.test(trimmed) ||   // bullets in reasoning
                trimmed === '';               // blank lines within reasoning

            if (isReasoning) {
                thinkLines.push(line);
                continue;
            }

            // Not reasoning anymore → switch to response
            zone = 'response';
            responseLines.push(line);
            continue;
        }

        if (zone === 'response') {
            responseLines.push(line);
        }
    }

    // If no "Thought for" was found, treat everything as response
    if (thinkHeader === '' && responseLines.length === 0) {
        responseLines = userLines;
        userLines = [];
    }

    // Build output HTML
    var htmlParts = [];
    var responseText = '';

    // Thinking block (collapsed)
    if (thinkHeader) {
        htmlParts.push('<details class="thinking"><summary>💭 ' +
            thinkHeader.replace(/</g, '&lt;') + '</summary>');
        if (thinkLines.length > 0) {
            var thinkText = thinkLines.join('\n').trim();
            htmlParts.push('<p class="think-body">' +
                thinkText.replace(/</g, '&lt;').replace(/\n/g, '<br>') + '</p>');
        }
        htmlParts.push('</details>');
    }

    // AI Response (visible)
    if (responseLines.length > 0) {
        var respText = responseLines.join('\n').trim();
        if (respText.length > 0) {
            var formatted = respText
                .replace(/</g, '&lt;')
                .replace(/>/g, '&gt;')
                .replace(/\n\n+/g, '</p><p>')
                .replace(/\n/g, '<br>');
            htmlParts.push('<div class="ai-response"><p>' + formatted + '</p></div>');
            responseText = respText;
        }
    }

    if (responseText.length < 1 && htmlParts.length === 0) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    return JSON.stringify({
        has_completed: true,
        source: 'tailwind',
        notify_count: 1,
        html: htmlParts.join(''),
        text_preview: responseText.substring(0, 500),
        text_length: responseText.length,
    });
})()
"#;

#[derive(Deserialize)]
struct RawResult {
    has_completed: bool,
    notify_count: usize,
    source: Option<String>,
    html: Option<String>,
    text_preview: Option<String>,
    text_length: Option<usize>,
}

fn parse_result(val: &serde_json::Value) -> Option<RawResult> {
    val.as_str().and_then(|s| serde_json::from_str(s).ok())
}

/// Extract the latest completed AI response from Antigravity.
pub async fn extract_latest(cdp: &Arc<CdpConnection>) -> Result<ChatStatus> {
    let contexts = cdp.get_runtime_context_ids().await;

    // Try each runtime context for .notify-user-container
    let known_ids: Vec<u64> = contexts.iter().map(|c| c.id).collect();
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, EXTRACT_JS).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed && raw.source.as_deref() == Some("notify") {
                    let preview: String = raw.text_preview.as_deref()
                        .unwrap_or("").chars().take(60).collect();
                    info!("📋 [ctx={}, NOTIFY] {} items, preview: {}",
                        ctx.id, raw.notify_count, preview);
                    return Ok(build_status(raw));
                }
                if raw.source.as_deref() == Some("notify_rejected") {
                    let reason = raw.text_preview.as_deref().unwrap_or("unknown");
                    let text_start: String = raw.html.as_deref()
                        .unwrap_or("").chars().take(100).collect();
                    info!("⚠️  [ctx={}, NOTIFY_REJECTED] reason={}, text_start={}",
                        ctx.id, reason, text_start);
                }
            }
        }
    }

    // Brute-force: try context IDs 1-10 (catches contexts created after CDP connection)
    for ctx_id in 1u64..=10 {
        if known_ids.contains(&ctx_id) { continue; }
        if let Ok(result) = cdp.evaluate_in_context(ctx_id, EXTRACT_JS).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed && raw.source.as_deref() == Some("notify") {
                    let preview: String = raw.text_preview.as_deref()
                        .unwrap_or("").chars().take(60).collect();
                    info!("📋 [ctx={}, NOTIFY/brute] {} items, preview: {}",
                        ctx_id, raw.notify_count, preview);
                    return Ok(build_status(raw));
                }
            }
        }
    }

    // Check default context (might contain .notify-user-container after reconnect)
    if let Ok(result) = cdp.evaluate(EXTRACT_JS).await {
        if let Some(raw) = parse_result(&result) {
            if raw.has_completed {
                let source = raw.source.as_deref().unwrap_or("?");
                let preview: String = raw.text_preview.as_deref()
                    .unwrap_or("").chars().take(60).collect();
                info!("📋 [default, {}] {} items, preview: {}",
                    source, raw.notify_count, preview);
                return Ok(build_status(raw));
            }
            // Debug: log if NOTIFY was rejected in default context too
            if raw.source.as_deref() == Some("notify_rejected") {
                let reason = raw.text_preview.as_deref().unwrap_or("unknown");
                let text_start: String = raw.html.as_deref()
                    .unwrap_or("").chars().take(100).collect();
                info!("⚠️  [default, NOTIFY_REJECTED] reason={}, text_start={}",
                    reason, text_start);
            }
        }
    }

    // Try fallback from any context
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, EXTRACT_JS).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed {
                    let preview: String = raw.text_preview.as_deref()
                        .unwrap_or("").chars().take(60).collect();
                    debug!("📋 [ctx={}, fallback] {} items, preview: {}",
                        ctx.id, raw.notify_count, preview);
                    return Ok(build_status(raw));
                }
            }
        }
    }

    debug!("📋 No chat content found across {} contexts", contexts.len());
    Ok(ChatStatus {
        has_completed: false,
        latest_response: None,
        notify_count: 0,
    })
}

fn build_status(raw: RawResult) -> ChatStatus {
    ChatStatus {
        has_completed: true,
        latest_response: Some(CompletedResponse {
            html: raw.html.unwrap_or_default(),
            text_preview: raw.text_preview.unwrap_or_default(),
            text_length: raw.text_length.unwrap_or(0),
            source: raw.source.unwrap_or_else(|| "unknown".to_string()),
        }),
        notify_count: raw.notify_count,
    }
}
