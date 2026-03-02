/**
 * OrbitGravity — Plan B: Minimal Remote Control
 *
 * Only 3 things:
 * 1. Send messages to Antigravity
 * 2. Show phase (idle/working/needs_action) + completed responses
 * 3. Accept / Reject / Stop actions
 */

(function () {
    'use strict';

    // ─── DOM refs ───
    const $ = id => document.getElementById(id);
    const screens = {
        launch: $('screen-launch'),
        windows: $('screen-windows'),
        chat: $('screen-chat'),
    };
    const els = {
        scanLabel: $('scan-label'),
        scanEndpoint: $('scan-endpoint'),
        windowsList: $('windows-list'),
        windowsCount: $('windows-count'),
        projectName: $('project-name'),
        connDot: $('conn-dot'),
        phaseBar: $('phase-bar'),
        phaseDot: $('phase-dot'),
        phaseText: $('phase-text'),
        phaseModel: $('phase-model'),
        reconnectBanner: $('reconnect-banner'),
        chatMessages: $('chat-messages'),
        emptyState: $('empty-state'),
        actionButtons: $('action-buttons'),
        btnAccept: $('btn-accept'),
        btnReject: $('btn-reject'),
        btnStop: $('btn-stop'),
        chatInput: $('chat-input'),
        btnSend: $('btn-send'),
        btnSettings: $('btn-settings'),
        btnSettingsClose: $('btn-settings-close'),
        settingsOverlay: $('settings-overlay'),
        settingsPanel: $('settings-panel'),
        btnSwitch: $('btn-switch'),
        btnDisconnect: $('btn-disconnect'),
        toastContainer: $('toast-container'),
    };

    // ─── State ───
    let ws = null;
    let currentPhase = 'idle';
    let reconnectTimer = null;

    // ─── Auth token (from URL ?token=xxx) ───
    const TOKEN = new URLSearchParams(location.search).get('token') || '';

    // ─── Screens ───
    function showScreen(name) {
        Object.values(screens).forEach(s => s.classList.remove('active'));
        screens[name].classList.add('active');
    }

    // ─── Toast ───
    function toast(msg, type = 'info') {
        const el = document.createElement('div');
        el.className = 'toast toast-' + type;
        el.textContent = msg;
        els.toastContainer.appendChild(el);
        setTimeout(() => el.classList.add('show'), 10);
        setTimeout(() => {
            el.classList.remove('show');
            setTimeout(() => el.remove(), 300);
        }, 2500);
    }

    // ─── API helpers ───
    const BASE = location.origin + '/api';

    async function api(path, opts = {}) {
        try {
            opts.headers = Object.assign({ 'Authorization': 'Bearer ' + TOKEN }, opts.headers || {});
            const resp = await fetch(BASE + path, opts);
            return await resp.json();
        } catch (e) {
            return { ok: false, error: e.message };
        }
    }

    // ─── Phase & UI update ───
    function updatePhase(phase, model, statusText) {
        currentPhase = phase;
        const bar = els.phaseBar;

        // Phase dot color and text
        bar.className = 'phase-bar phase-' + phase;
        els.phaseDot.className = 'phase-dot phase-dot-' + phase;

        switch (phase) {
            case 'idle':
                els.phaseText.textContent = 'Idle';
                break;
            case 'working':
                els.phaseText.textContent = statusText || 'AI is working...';
                break;
            case 'needs_action':
                els.phaseText.textContent = 'Action required';
                break;
        }

        if (model) {
            els.phaseModel.textContent = model;
            els.phaseModel.style.display = '';
        } else {
            els.phaseModel.style.display = 'none';
        }

        // Show/hide action buttons based on phase
        els.btnAccept.style.display = phase === 'needs_action' ? '' : 'none';
        els.btnReject.style.display = phase === 'needs_action' ? '' : 'none';
        els.btnStop.style.display = phase === 'working' ? '' : 'none';
    }

    // ─── Display completed response ───
    function showCompletedResponse(html, textPreview, notifyCount, source, phase) {
        els.emptyState.style.display = 'none';

        const isWorking = phase === 'Working';

        // During Working: update the existing "live" card in-place
        let liveCard = els.chatMessages.querySelector('.response-card.live');

        if (isWorking) {
            if (liveCard) {
                // Update content of existing live card
                const content = liveCard.querySelector('.response-content');
                if (content) content.innerHTML = html;
                // Update badge to reflect source
                const badge = liveCard.querySelector('.response-badge');
                if (badge) {
                    badge.className = 'response-badge' + (source === 'notify' ? '' : ' badge-fallback');
                    badge.textContent = source === 'notify' ? '✓ AI Response' : '📋 AI Response (text)';
                }
            } else {
                // Create the live card
                liveCard = appendTurnCard(html, source, null);
                liveCard.classList.add('live');
            }
        } else {
            // Idle (final response): finalize
            if (liveCard) {
                // Update live card content with final version and remove .live
                const content = liveCard.querySelector('.response-content');
                if (content) content.innerHTML = html;
                const badge = liveCard.querySelector('.response-badge');
                if (badge) {
                    badge.className = 'response-badge' + (source === 'notify' ? '' : ' badge-fallback');
                    badge.textContent = source === 'notify' ? '✓ AI Response' : '📋 AI Response (text)';
                }
                liveCard.classList.remove('live');
            } else {
                // No live card — check if this content is already shown (prevent duplicates)
                const existing = els.chatMessages.querySelectorAll('.response-card');
                const newText = (textPreview || '').substring(0, 100);
                let isDuplicate = false;
                if (newText.length > 10) {
                    existing.forEach(function (card) {
                        const ct = (card.innerText || '').substring(0, 100);
                        if (ct.indexOf(newText.substring(0, 50)) >= 0) {
                            isDuplicate = true;
                        }
                    });
                }
                if (!isDuplicate) {
                    appendTurnCard(html, source, null);
                }
            }
        }

        // Auto-scroll
        els.chatMessages.scrollTop = els.chatMessages.scrollHeight;
    }

    // ─── Append a single turn card to the chat ───
    function appendTurnCard(html, source, timestamp) {
        const card = document.createElement('div');
        card.className = 'response-card';

        // Timestamp header if available
        if (timestamp) {
            const ts = document.createElement('div');
            ts.className = 'turn-timestamp';
            ts.textContent = formatTime(timestamp);
            card.appendChild(ts);
        }

        const badge = document.createElement('div');
        badge.className = 'response-badge' + (source === 'notify' ? '' : ' badge-fallback');
        badge.textContent = source === 'notify'
            ? '✓ AI Response'
            : '📋 AI Response (text)';
        card.appendChild(badge);

        const content = document.createElement('div');
        content.className = 'response-content';
        content.innerHTML = html;
        card.appendChild(content);

        els.chatMessages.appendChild(card);
        return card;
    }

    // ─── Show history: render all historical turns ───
    function showHistory(turns) {
        if (!turns || turns.length === 0) return;

        els.emptyState.style.display = 'none';

        // Clear existing cards
        const existing = els.chatMessages.querySelectorAll('.response-card');
        existing.forEach(c => c.remove());

        // Render each historical turn
        turns.forEach(turn => {
            appendTurnCard(turn.html, turn.source || 'tailwind', turn.created_at);
        });

        // Auto-scroll to latest
        requestAnimationFrame(() => {
            els.chatMessages.scrollTop = els.chatMessages.scrollHeight;
        });
    }

    // ─── Format timestamp ───
    function formatTime(isoString) {
        try {
            const d = new Date(isoString + 'Z'); // SQLite stores UTC
            return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
        } catch {
            return '';
        }
    }

    // ─── Open/Proceed button click handler (event delegation) ───
    document.addEventListener('click', async function (e) {
        const btn = e.target.closest('[data-orbit-action]');
        if (!btn) return;

        const action = btn.getAttribute('data-orbit-action');

        if (action === 'open-artifact') {
            const title = btn.getAttribute('data-artifact-title') || 'Artifact';
            btn.textContent = '⏳';
            try {
                const resp = await fetch('/api/artifact?token=' + TOKEN + '&title=' + encodeURIComponent(title));
                const data = await resp.json();
                if (data.ok) {
                    openArtifactModal(data.title, data.html);
                } else {
                    showToast('⚠️ ' + (data.error || 'Failed to load'), 'error');
                }
            } catch (err) {
                showToast('⚠️ Network error', 'error');
            }
            btn.textContent = 'Open';
        }

        if (action === 'proceed') {
            btn.textContent = '⏳';
            try {
                const resp = await fetch('/api/click?token=' + TOKEN, {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ button_text: 'Proceed' }),
                });
                const data = await resp.json();
                if (data.ok) {
                    btn.textContent = '✓ Done';
                    btn.style.opacity = '0.5';
                    btn.style.pointerEvents = 'none';
                    showToast('✅ Proceed clicked', 'success');
                } else {
                    btn.textContent = 'Proceed';
                    showToast('⚠️ ' + (data.error || 'Failed'), 'error');
                }
            } catch (err) {
                btn.textContent = 'Proceed';
                showToast('⚠️ Network error', 'error');
            }
        }
    });

    // ─── Artifact modal ───
    function openArtifactModal(title, html) {
        document.getElementById('artifact-modal-title').textContent = title;
        document.getElementById('artifact-modal-body').innerHTML = html;
        document.getElementById('artifact-modal').classList.add('active');
    }

    function closeArtifactModal() {
        document.getElementById('artifact-modal').classList.remove('active');
    }

    document.getElementById('artifact-modal-close').addEventListener('click', closeArtifactModal);
    document.getElementById('artifact-modal').addEventListener('click', function (e) {
        if (e.target === this) closeArtifactModal();  // Click outside to close
    });

    // ─── WebSocket ───
    function connectWs() {
        const proto = location.protocol === 'https:' ? 'wss' : 'ws';
        const url = proto + '://' + location.host + '/ws?token=' + TOKEN;

        ws = new WebSocket(url);

        ws.onopen = () => {
            els.connDot.className = 'connection-dot connected';
            els.reconnectBanner.classList.remove('show');
            if (reconnectTimer) { clearTimeout(reconnectTimer); reconnectTimer = null; }
        };

        ws.onmessage = (evt) => {
            try {
                const msg = JSON.parse(evt.data);
                handleWsMessage(msg);
            } catch (e) { /* ignore */ }
        };

        ws.onclose = () => {
            els.connDot.className = 'connection-dot';
            els.reconnectBanner.classList.add('show');
            scheduleReconnect();
        };

        ws.onerror = () => {
            els.connDot.className = 'connection-dot';
        };
    }

    function scheduleReconnect() {
        if (reconnectTimer) return;
        reconnectTimer = setTimeout(() => {
            reconnectTimer = null;
            connectWs();
        }, 3000);
    }

    function handleWsMessage(msg) {
        switch (msg.type) {
            case 'state_update':
                updatePhase(msg.data.phase, msg.data.model, msg.data.status_text);
                break;

            case 'history':
                showHistory(msg.data.turns);
                break;

            case 'completed_response':
                showCompletedResponse(
                    msg.data.html,
                    msg.data.text_preview,
                    msg.data.notify_count,
                    msg.data.source || 'unknown',
                    msg.data.phase || 'Idle'
                );
                break;
        }
    }

    // ─── Scan & Connect ───
    async function startScan() {
        showScreen('launch');
        els.scanLabel.textContent = 'Scanning for targets...';

        let retries = 0;
        const maxRetries = 10;

        const doScan = async () => {
            const result = await api('/windows');
            if (result.windows && result.windows.length > 0) {
                showWindowList(result.windows);
            } else if (retries < maxRetries) {
                retries++;
                els.scanLabel.textContent = 'Scanning... (' + retries + '/' + maxRetries + ')';
                setTimeout(doScan, 2000);
            } else {
                els.scanLabel.textContent = 'No Antigravity windows found.';
            }
        };
        doScan();
    }

    function showWindowList(windows) {
        showScreen('windows');
        els.windowsCount.textContent = windows.length + ' TARGET' + (windows.length > 1 ? 'S' : '') + ' ACQUIRED';
        els.windowsList.innerHTML = '';

        windows.forEach(w => {
            const card = document.createElement('div');
            card.className = 'window-card';
            card.innerHTML =
                '<div class="window-title">' + escapeHtml(w.title || 'Untitled') + '</div>' +
                '<div class="window-url">' + escapeHtml((w.url || '').substring(0, 60)) + '</div>';
            card.addEventListener('click', () => connectToWindow(w.id));
            els.windowsList.appendChild(card);
        });
    }

    async function connectToWindow(windowId) {
        els.scanLabel.textContent = 'Connecting...';
        showScreen('launch');

        const result = await api('/connect', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ target_id: windowId }),
        });

        if (result.ok) {
            els.projectName.textContent = (result.title || 'Antigravity').substring(0, 30);
            showScreen('chat');
            connectWs();
            updatePhase('idle', '', '');
            toast('Connected!', 'success');
        } else {
            toast('Connection failed: ' + (result.error || ''), 'error');
            startScan();
        }
    }

    // ─── Send message ───
    async function sendMessage() {
        const text = els.chatInput.value.trim();
        if (!text) return;

        els.chatInput.value = '';
        els.btnSend.disabled = true;
        autoResizeInput();

        // Show sent message
        els.emptyState.style.display = 'none';
        const sentCard = document.createElement('div');
        sentCard.className = 'sent-card';
        sentCard.textContent = text;
        els.chatMessages.appendChild(sentCard);
        els.chatMessages.scrollTop = els.chatMessages.scrollHeight;

        const result = await api('/chat', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ text }),
        });

        if (result.ok) {
            toast('Message sent', 'success');
        } else {
            toast('Send failed: ' + (result.error || ''), 'error');
        }
    }

    // ─── Actions ───
    async function doAccept() {
        const r = await api('/accept', { method: 'POST' });
        toast(r.ok ? 'Accepted' : 'Accept failed', r.ok ? 'success' : 'error');
    }

    async function doReject() {
        const r = await api('/reject', { method: 'POST' });
        toast(r.ok ? 'Rejected' : 'Reject failed', r.ok ? 'success' : 'error');
    }

    async function doStop() {
        const r = await api('/stop', { method: 'POST' });
        toast(r.ok ? 'Stopped' : 'Stop failed', r.ok ? 'success' : 'error');
    }

    // ─── Settings ───
    function openSettings() {
        els.settingsOverlay.classList.add('active');
        els.settingsPanel.classList.add('active');
    }

    function closeSettings() {
        els.settingsOverlay.classList.remove('active');
        els.settingsPanel.classList.remove('active');
    }

    async function switchWorkspace() {
        closeSettings();
        await api('/disconnect', { method: 'POST' });
        if (ws) ws.close();
        els.chatMessages.innerHTML = '';
        els.emptyState.style.display = '';
        els.chatMessages.appendChild(els.emptyState);
        startScan();
    }

    async function disconnect() {
        closeSettings();
        await api('/disconnect', { method: 'POST' });
        if (ws) ws.close();
        els.chatMessages.innerHTML = '';
        els.emptyState.style.display = '';
        els.chatMessages.appendChild(els.emptyState);
        startScan();
    }

    // ─── Utils ───
    function escapeHtml(str) {
        const d = document.createElement('div');
        d.textContent = str;
        return d.innerHTML;
    }

    function autoResizeInput() {
        const el = els.chatInput;
        el.style.height = 'auto';
        el.style.height = Math.min(el.scrollHeight, 120) + 'px';
        els.btnSend.disabled = el.value.trim().length === 0;
    }

    // ─── Init ───
    function init() {
        // Input handling
        els.chatInput.addEventListener('input', autoResizeInput);
        els.chatInput.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                sendMessage();
            }
        });

        // Buttons
        els.btnSend.addEventListener('click', sendMessage);
        els.btnAccept.addEventListener('click', doAccept);
        els.btnReject.addEventListener('click', doReject);
        els.btnStop.addEventListener('click', doStop);
        els.btnSettings.addEventListener('click', openSettings);
        els.btnSettingsClose.addEventListener('click', closeSettings);
        els.settingsOverlay.addEventListener('click', closeSettings);
        els.btnSwitch.addEventListener('click', switchWorkspace);
        els.btnDisconnect.addEventListener('click', disconnect);

        // Rescan button
        const btnRescan = $('btn-rescan');
        if (btnRescan) btnRescan.addEventListener('click', (e) => { e.preventDefault(); startScan(); });

        // Start
        startScan();
    }

    document.addEventListener('DOMContentLoaded', init);
})();
