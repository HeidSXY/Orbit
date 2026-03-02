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
    // Strategy: clone the AI response div and clean UI chrome, preserving structure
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

    // Find the LAST meaningful turn
    var children = container.children;
    var lastChild = null;
    for (var ci = children.length - 1; ci >= 0; ci--) {
        var text = (children[ci].innerText || '').trim();
        if (text.length < 3) continue;
        if (/^\s*\/\*/.test(text) || text.indexOf('--color-') >= 0) continue;
        if (/^(Good|Bad)\s*$/i.test(text) || text === 'Good\nBad') continue;
        lastChild = children[ci];
        break;
    }

    if (!lastChild) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    // The turn has ~3 children: [0]=user bubble, [1]=AI response, [2]=hidden feedback
    // Find the AI response div (the one with actual content, not the user bubble)
    var aiDiv = null;
    var userBubbleText = '';
    for (var ti = 0; ti < lastChild.children.length; ti++) {
        var kid = lastChild.children[ti];
        var kidCls = (kid.className || '').toString();
        var kidText = (kid.innerText || '').trim();
        // Skip hidden elements
        if (kidCls.indexOf('hidden') >= 0 || kidCls.indexOf('opacity-0') >= 0) continue;
        // Skip feedback area (Good/Bad only)
        if (/^(Good|Bad|Good\s*Bad|Bad\s*Good)\s*$/i.test(kidText)) continue;
        // User message bubble (rounded, colored bg)
        if (kidCls.indexOf('rounded') >= 0 && kidCls.indexOf('bg-') >= 0 && kidText.length < 500) {
            userBubbleText = kidText;
            continue;
        }
        // The remaining big div is the AI response (pick the LONGEST one)
        if (kidText.length > 10 && (!aiDiv || kidText.length > (aiDiv.innerText || '').length)) {
            aiDiv = kid;
        }
    }

    if (!aiDiv) {
        // Fallback: use lastChild itself
        aiDiv = lastChild;
    }

    // Clone and clean the AI response div
    var clone = aiDiv.cloneNode(true);

    // Remove UI chrome
    clone.querySelectorAll('svg').forEach(function(s) { s.remove(); });
    clone.querySelectorAll('style').forEach(function(s) { s.remove(); });
    // Remove feedback buttons (Good/Bad/Copy etc)
    clone.querySelectorAll('button').forEach(function(b) {
        var txt = (b.innerText || '').trim();
        if (txt === 'Open') {
            b.setAttribute('data-orbit-action', 'open-artifact');
        } else if (txt === 'Proceed') {
            b.setAttribute('data-orbit-action', 'proceed');
        } else if (/^(Good|Bad|Copy|Copied|Retry)$/i.test(txt) || txt === '') {
            b.remove();
        }
    });
    // Remove hidden/invisible elements
    clone.querySelectorAll('[class*="opacity-0"]').forEach(function(e) { e.remove(); });
    clone.querySelectorAll('[class*="hidden"]').forEach(function(e) {
        if (!e.closest('pre') && !e.closest('code')) e.remove();
    });
    // Remove feedback containers (whitespace-nowrap is a common marker)
    clone.querySelectorAll('[class*="whitespace-nowrap"]').forEach(function(e) {
        var t = (e.innerText || '').trim();
        if (/^(Good|Bad|Good\s+Bad)\s*$/i.test(t)) e.remove();
    });
    // Remove any remaining elements that are just Good/Bad text
    clone.querySelectorAll('div, span').forEach(function(e) {
        var t = (e.innerText || '').trim();
        if (t === 'Good' || t === 'Bad' || t === 'Good\nBad' || t === 'Good Bad') {
            if (e.children.length <= 1) e.remove();
        }
    });

    // Extract thinking header if present
    var thinkHeader = '';
    var thinkHtml = '';
    var mainHtml = '';
    var foundThought = false;

    for (var di = 0; di < clone.children.length; di++) {
        var child = clone.children[di];
        var childText = (child.innerText || '').trim();

        // Detect "Thought for Xs" block
        if (!foundThought && /^Thought for /i.test(childText)) {
            thinkHeader = childText.split('\n')[0]; // first line = header
            // Rest is thinking content
            var thinkRest = childText.split('\n').slice(1).join('\n').trim();
            if (thinkRest.length > 0) {
                thinkHtml = '<p class="think-body">' + 
                    thinkRest.replace(/</g, '&lt;').replace(/\n/g, '<br>') + '</p>';
            }
            foundThought = true;
            child.remove();
            di--;
            continue;
        }
    }

    mainHtml = clone.innerHTML;

    // Build output
    var htmlParts = [];
    if (thinkHeader) {
        htmlParts.push('<details class="thinking"><summary>💭 ' +
            thinkHeader.replace(/</g, '&lt;') + '</summary>');
        if (thinkHtml) htmlParts.push(thinkHtml);
        htmlParts.push('</details>');
    }
    if (mainHtml.trim().length > 0) {
        htmlParts.push('<div class="ai-response">' + mainHtml + '</div>');
    }

    var responseText = (clone.innerText || '').trim();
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
