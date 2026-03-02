//! Actions engine — Accept/Reject/Stop/Send via CDP
//!
//! Follows AntiBridge patterns: keyboard shortcuts as primary method,
//! DOM click as fallback.

use std::sync::Arc;
use std::time::Duration;

use tracing::{info, warn};

use crate::cdp::CdpConnection;
use crate::Result;

/// Send a chat message by typing into Antigravity's chat input.
/// Searches ALL execution contexts (not just default) since the chat
/// input typically lives in context 2 (main Antigravity content).
pub async fn send_message(cdp: &Arc<CdpConnection>, text: &str) -> Result<()> {
    let preview: String = text.chars().take(40).collect();
    info!("📝 Sending message: {}...", preview);

    // JS to focus the chat input
    let focus_js = r#"
    (function() {
        // Strategy 1: Claw's chat input — contenteditable div with cursor-text class
        const chatDivs = document.querySelectorAll('[contenteditable="true"]');
        for (const el of chatDivs) {
            if (el.closest('.xterm, [class*="terminal"]')) continue;
            // Skip code editor elements
            if (el.classList.contains('native-edit-context')) continue;
            if (el.closest('.overflow-guard')) continue;
            // Chat input typically has cursor-text in its class
            if (el.className.includes('cursor-text') || el.className.includes('max-h-')) {
                el.focus();
                el.click();
                return 'focused_chat_div';
            }
        }

        // Strategy 2: Standard textarea with chat-like placeholder
        const textareas = document.querySelectorAll('textarea');
        for (const el of textareas) {
            if (el.closest('.xterm, [class*="terminal"]')) continue;
            if (el.classList.contains('ime-text-area')) continue;
            if (el.closest('.overflow-guard')) continue;
            const placeholder = (el.placeholder || el.getAttribute('aria-label') || '').toLowerCase();
            if (placeholder.includes('message') || placeholder.includes('ask') ||
                placeholder.includes('chat') || placeholder.includes('prompt') ||
                placeholder.includes('type')) {
                el.focus();
                el.click();
                return 'focused_textarea';
            }
        }

        // Strategy 3: Fallback — any visible contenteditable NOT in editor
        for (const el of chatDivs) {
            if (el.closest('.xterm, [class*="terminal"], .overflow-guard')) continue;
            if (el.classList.contains('native-edit-context')) continue;
            if (el.offsetHeight > 0) {
                el.focus();
                el.click();
                return 'focused_fallback';
            }
        }

        return 'not_found';
    })()
    "#;

    // Try ALL execution contexts (main app is often in ctx 2, not default)
    let contexts = cdp.get_runtime_context_ids().await;
    let mut focused = false;
    let mut focus_context_id: Option<u64> = None;

    // Try the main page context first
    if let Ok(result) = cdp.evaluate(focus_js).await {
        let status = result.as_str().unwrap_or("not_found");
        if status != "not_found" {
            info!("🎯 Focus result (default ctx): {}", status);
            focused = true;
        }
    }

    // If default context didn't find input, try other contexts
    if !focused {
        for ctx in &contexts {
            if let Ok(result) = cdp.evaluate_in_context(ctx.id, focus_js).await {
                let status = result.as_str().unwrap_or("not_found");
                if status != "not_found" {
                    info!("🎯 Focus result (ctx={}): {}", ctx.id, status);
                    focused = true;
                    focus_context_id = Some(ctx.id);
                    break;
                }
            }
        }
    }

    if !focused {
        warn!("⚠️ Could not find chat input in any context");
        return Err(crate::error::OrbitError::CommandFailed(
            "Chat input not found".into(),
        ));
    }

    tokio::time::sleep(Duration::from_millis(100)).await;

    // Step 2: Clear existing text via JS
    let clear_js = r#"
    (function() {
        const el = document.activeElement;
        if (el && el.getAttribute('contenteditable') === 'true') {
            el.textContent = '';
        } else if (el && el.tagName === 'TEXTAREA') {
            el.value = '';
        }
    })()
    "#;

    if let Some(ctx_id) = focus_context_id {
        let _ = cdp.evaluate_in_context(ctx_id, clear_js).await;
    } else {
        let _ = cdp.evaluate(clear_js).await;
    }

    tokio::time::sleep(Duration::from_millis(50)).await;

    // Step 3: Insert text
    cdp.type_text(text).await?;

    tokio::time::sleep(Duration::from_millis(50)).await;

    // Step 4: Press Enter to send
    cdp.press_key("Enter").await?;

    info!("✅ Message sent ({} chars)", text.len());
    Ok(())
}

/// Accept the current action (Accept All)
/// Uses Ctrl+Shift+Enter or CDP click
pub async fn accept(cdp: &Arc<CdpConnection>) -> Result<()> {
    info!("🟢 Accept action");

    let click_js = r#"
    (function() {
        // Find and click Accept button
        const btns = document.querySelectorAll('button, [role="button"]');
        for (const btn of btns) {
            const text = (btn.textContent || '').toLowerCase();
            const label = (btn.getAttribute('aria-label') || '').toLowerCase();
            if (text.includes('accept') || label.includes('accept')) {
                btn.click();
                return 'clicked';
            }
        }
        return 'not_found';
    })()
    "#;

    // Try all contexts (accept button may be in context 2)
    let mut found = false;
    let contexts = cdp.get_runtime_context_ids().await;

    // Default context first
    if let Ok(result) = cdp.evaluate(click_js).await {
        if result.as_str() == Some("clicked") {
            found = true;
        }
    }

    if !found {
        for ctx in &contexts {
            if let Ok(result) = cdp.evaluate_in_context(ctx.id, click_js).await {
                if result.as_str() == Some("clicked") {
                    info!("🟢 Accept clicked in ctx={}", ctx.id);
                    found = true;
                    break;
                }
            }
        }
    }

    if !found {
        warn!("Accept button not found, trying keyboard shortcut");
        send_key_combo(cdp, &["Control", "Shift"], "Enter").await?;
    }

    Ok(())
}

/// Reject the current action
pub async fn reject(cdp: &Arc<CdpConnection>) -> Result<()> {
    info!("🔴 Reject action");

    let click_js = r#"
    (function() {
        const btns = document.querySelectorAll('button, [role="button"]');
        for (const btn of btns) {
            const text = (btn.textContent || '').toLowerCase();
            const label = (btn.getAttribute('aria-label') || '').toLowerCase();
            if (text.includes('reject') || label.includes('reject') ||
                text.includes('discard') || label.includes('discard')) {
                btn.click();
                return 'clicked';
            }
        }
        return 'not_found';
    })()
    "#;

    // Try all contexts
    let mut found = false;
    let contexts = cdp.get_runtime_context_ids().await;

    if let Ok(result) = cdp.evaluate(click_js).await {
        if result.as_str() == Some("clicked") {
            found = true;
        }
    }

    if !found {
        for ctx in &contexts {
            if let Ok(result) = cdp.evaluate_in_context(ctx.id, click_js).await {
                if result.as_str() == Some("clicked") {
                    info!("🔴 Reject clicked in ctx={}", ctx.id);
                    found = true;
                    break;
                }
            }
        }
    }

    if !found {
        warn!("Reject button not found");
    }

    Ok(())
}

/// Stop current AI generation
pub async fn stop_generation(cdp: &Arc<CdpConnection>) -> Result<()> {
    info!("⏹️ Stop generation");

    let click_js = r#"
    (function() {
        // Antigravity-specific stop button selectors
        const selectors = [
            '[data-tooltip-id*="cancel"]',
            '.bg-red-500',
            'button[aria-label*="Stop" i]',
            'button[aria-label*="Cancel" i]',
        ];
        for (const sel of selectors) {
            const btn = document.querySelector(sel);
            if (btn) { btn.click(); return 'clicked:' + sel; }
        }
        // Fallback: find by text
        const btns = document.querySelectorAll('button, [role="button"]');
        for (const btn of btns) {
            const text = (btn.textContent || '').toLowerCase();
            if (text.includes('stop') || text.includes('cancel')) {
                btn.click();
                return 'clicked:text';
            }
        }
        return 'not_found';
    })()
    "#;

    // Try all contexts
    let mut found = false;
    let contexts = cdp.get_runtime_context_ids().await;

    if let Ok(result) = cdp.evaluate(click_js).await {
        let s = result.as_str().unwrap_or("not_found");
        if s.starts_with("clicked") {
            found = true;
        }
    }

    if !found {
        for ctx in &contexts {
            if let Ok(result) = cdp.evaluate_in_context(ctx.id, click_js).await {
                let s = result.as_str().unwrap_or("not_found");
                if s.starts_with("clicked") {
                    info!("⏹️ Stop clicked in ctx={}", ctx.id);
                    found = true;
                    break;
                }
            }
        }
    }

    if !found {
        warn!("Stop button not found, sending Escape");
        cdp.press_key("Escape").await?;
    }

    Ok(())
}

/// Send a key combination (e.g., Ctrl+Shift+Enter)
async fn send_key_combo(cdp: &Arc<CdpConnection>, modifiers: &[&str], key: &str) -> Result<()> {
    // Press modifiers down
    for m in modifiers {
        cdp.send_command(
            "Input.dispatchKeyEvent",
            serde_json::json!({
                "type": "keyDown",
                "key": m,
            }),
        )
        .await?;
    }

    // Press the main key
    cdp.press_key(key).await?;

    // Release modifiers
    for m in modifiers.iter().rev() {
        cdp.send_command(
            "Input.dispatchKeyEvent",
            serde_json::json!({
                "type": "keyUp",
                "key": m,
            }),
        )
        .await?;
    }

    Ok(())
}
