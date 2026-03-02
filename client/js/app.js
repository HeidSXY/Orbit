/**
 * OrbitGravity — Antigravity Remote Control
 * Main application logic
 */

class OrbitGravity {
    constructor() {
        this.ws = null;
        this.token = null;
        this.connected = false;
        this.projectName = '';
        this.isScrolledUp = false;
        this.startTime = Date.now();
        this._scanRetries = 0;
        this._maxScanRetries = 10;
        this._reconnectTimer = null;
        this._cdpEndpoint = '';
        this.init();
    }

    init() {
        // Read token from URL or localStorage
        const params = new URLSearchParams(location.search);
        this.token = params.get('token') || localStorage.getItem('og_token');
        if (this.token) {
            localStorage.setItem('og_token', this.token);
            // Clean URL
            if (params.has('token')) {
                history.replaceState(null, '', '/');
            }
        }

        this.bindEvents();
        if (this.token) {
            // Check if we have a previously connected target
            const savedTarget = localStorage.getItem('og_target_id');
            const savedProject = localStorage.getItem('og_project_name');
            if (savedTarget) {
                console.log('🔄 Auto-reconnecting to', savedProject || savedTarget);
                this.autoReconnect(savedTarget, savedProject || '');
            } else {
                this.startScan();
            }
        } else {
            this.showManualTokenInput();
        }
    }

    // ===== Navigation =====
    showScreen(id) {
        document.querySelectorAll('.screen').forEach(s => s.classList.remove('active'));
        const screen = document.getElementById(id);
        if (screen) screen.classList.add('active');
    }

    // ===== API =====
    async api(endpoint, options = {}) {
        const headers = { 'Content-Type': 'application/json' };
        if (this.token) headers['Authorization'] = `Bearer ${this.token}`;
        try {
            const res = await fetch(`/api${endpoint}`, { ...options, headers });
            if (res.status === 401) {
                this.toast('Auth failed — invalid token', 'error');
                localStorage.removeItem('og_token');
                this.showScreen('screen-launch');
                return { error: 'unauthorized' };
            }
            return res.json();
        } catch (e) {
            console.error(`API ${endpoint} failed:`, e);
            return { error: e.message };
        }
    }

    // ===== Scanning =====
    async startScan() {
        this.showScreen('screen-launch');
        this._scanRetries = 0;
        this._doScan();
    }

    async _doScan() {
        const scanLabel = document.getElementById('scan-label');
        const scanEndpoint = document.getElementById('scan-endpoint');
        const connectError = document.getElementById('connect-error');

        scanLabel.textContent = 'SCANNING FOR TARGETS...';
        connectError.classList.add('hidden');
        scanEndpoint.textContent = `Token: ${this.token?.slice(0, 8)}...`;

        try {
            const data = await this.api('/windows');
            if (data.error) {
                scanLabel.textContent = 'SCAN FAILED';
                connectError.textContent = 'Unable to reach Antigravity. Make sure --remote-debugging-port=9000 is enabled.';
                connectError.classList.remove('hidden');
                return;
            }

            const windows = data.windows || [];
            if (windows.length === 0) {
                this._scanRetries++;
                if (this._scanRetries >= this._maxScanRetries) {
                    scanLabel.textContent = 'SCAN TIMEOUT';
                    connectError.textContent = 'No windows found after multiple attempts. Tap Rescan to try again.';
                    connectError.classList.remove('hidden');
                    return;
                }
                scanLabel.textContent = `NO TARGETS FOUND (${this._scanRetries}/${this._maxScanRetries})`;
                connectError.textContent = 'No Antigravity windows detected. Retrying...';
                connectError.classList.remove('hidden');
                const delay = Math.min(3000 * Math.pow(1.5, this._scanRetries - 1), 15000);
                setTimeout(() => this._doScan(), delay);
                return;
            }

            this._scanRetries = 0;
            this.showWindows(windows);
        } catch (e) {
            scanLabel.textContent = 'CONNECTION ERROR';
            connectError.textContent = `Failed to scan: ${e.message}`;
            connectError.classList.remove('hidden');
        }
    }

    // ===== Window Selection =====
    showWindows(windows) {
        this.showScreen('screen-windows');
        const list = document.getElementById('windows-list');
        const count = document.getElementById('windows-count');
        count.textContent = `${windows.length} TARGET${windows.length > 1 ? 'S' : ''} ACQUIRED`;

        list.innerHTML = windows.map((w, i) => {
            const name = w.project_name || w.title.split(' — ')[0] || w.title;
            const letter = name[0].toUpperCase();
            const colorClass = i % 2 === 0 ? 'purple' : 'blue';
            return `
                <div class="window-card" data-id="${this.escapeAttr(w.id)}" data-ws="${this.escapeAttr(w.web_socket_debugger_url || '')}" data-title="${this.escapeAttr(name)}">
                    <div class="avatar ${colorClass}">${this.escapeHtml(letter)}</div>
                    <div class="info">
                        <div class="project-name">${this.escapeHtml(name)}</div>
                        <div class="project-title">${this.escapeHtml(w.title)}</div>
                    </div>
                    <span class="chevron">›</span>
                </div>
            `;
        }).join('');

        list.querySelectorAll('.window-card').forEach(card => {
            card.addEventListener('click', () => this.connectToWindow(card));
        });
    }

    async connectToWindow(card) {
        const id = card.dataset.id;
        const title = card.dataset.title;
        card.querySelector('.chevron').textContent = '⋯';
        card.style.pointerEvents = 'none';

        try {
            const res = await this.api('/connect', {
                method: 'POST',
                body: JSON.stringify({ target_id: id }),
            });

            if (res.error) {
                card.querySelector('.chevron').textContent = '!';
                card.style.pointerEvents = '';
                this.toast(`Failed to connect: ${res.error}`, 'error');
                return;
            }

            // Save for auto-reconnect on refresh
            localStorage.setItem('og_target_id', id);
            localStorage.setItem('og_project_name', title);

            this.projectName = title;
            this.connected = true;
            this.showChat();
            this.connectWebSocket();
        } catch (e) {
            card.querySelector('.chevron').textContent = '›';
            card.style.pointerEvents = '';
            this.toast(`Connection failed: ${e.message}`, 'error');
        }
    }

    // Auto-reconnect to a previously connected target
    async autoReconnect(targetId, projectName) {
        try {
            const res = await this.api('/connect', {
                method: 'POST',
                body: JSON.stringify({ target_id: targetId }),
            });

            if (res.error) {
                console.warn('Auto-reconnect failed, showing scan', res.error);
                localStorage.removeItem('og_target_id');
                localStorage.removeItem('og_project_name');
                this.startScan();
                return;
            }

            this.projectName = res.project || projectName;
            this.connected = true;
            this.showChat();
            this.connectWebSocket();
            console.log('✅ Auto-reconnected to', this.projectName);
        } catch (e) {
            console.warn('Auto-reconnect error:', e);
            localStorage.removeItem('og_target_id');
            localStorage.removeItem('og_project_name');
            this.startScan();
        }
    }

    // ===== Chat Screen =====
    showChat() {
        this.showScreen('screen-chat');
        document.getElementById('project-name').textContent = this.projectName;
        document.getElementById('settings-workspace').textContent = this.projectName;
    }

    // ===== WebSocket =====
    connectWebSocket() {
        // M3: clear any pending reconnect timer
        clearTimeout(this._reconnectTimer);
        if (this.ws) { this.ws.close(); this.ws = null; }

        const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
        const url = `${proto}//${location.host}/ws?token=${this.token}`;
        this.ws = new WebSocket(url);

        this.ws.onopen = () => {
            console.log('✅ WebSocket connected');
            document.getElementById('conn-dot').classList.remove('disconnected');
            document.getElementById('reconnect-banner').classList.remove('visible');
        };

        this.ws.onmessage = (e) => {
            try {
                const msg = JSON.parse(e.data);
                this.handleWsMessage(msg);
            } catch (err) {
                console.warn('WS parse error:', err);
            }
        };

        this.ws.onclose = () => {
            console.warn('WebSocket disconnected');
            document.getElementById('conn-dot').classList.add('disconnected');
            document.getElementById('reconnect-banner').classList.add('visible');
            // M3: debounced auto-reconnect
            if (this.connected) {
                clearTimeout(this._reconnectTimer);
                this._reconnectTimer = setTimeout(() => this.connectWebSocket(), 3000);
            }
        };

        this.ws.onerror = (e) => {
            console.error('WS error:', e);
        };
    }

    handleWsMessage(msg) {
        console.log(`📨 WS [${msg.type}]`, msg.data?.turns?.length ?? '');

        switch (msg.type) {
            case 'state_update':
                this.updateState(msg.data);
                break;
            case 'chat_snapshot':
                this.handleChatSnapshot(msg.data);
                break;
            case 'chat_message':
                this.addChatMessage(msg.data);
                break;
            case 'action_required':
            case 'interactive':
                this.addInteractiveCard(msg.data);
                break;
            case 'notification':
                this.toast(msg.data.message, msg.data.level || 'info');
                break;
            case 'connection':
                if (msg.data.status === 'connected') {
                    this.toast(`Connected to ${msg.data.title || 'Antigravity'}`, 'success');
                }
                break;
        }
    }

    // Handle full chat snapshot — clear and re-render everything
    handleChatSnapshot(data) {
        const container = document.getElementById('chat-messages');
        container.innerHTML = '';

        if (data.turns && data.turns.length > 0) {
            data.turns.forEach(turn => this.addTurnFromHTML(turn));
        } else {
            container.innerHTML = `
                <div id="empty-state" class="empty-state">
                    <div class="empty-icon">
                        <div class="loading-spinner"></div>
                    </div>
                    <p>Scanning Antigravity chat...</p>
                    <p class="status-detail">Looking for chat content</p>
                </div>`;
        }
    }

    // Append a single turn to the chat container
    addTurnFromHTML(turn) {
        const container = document.getElementById('chat-messages');
        const emptyState = document.getElementById('empty-state');
        if (emptyState) emptyState.remove();

        const el = document.createElement('div');
        el.classList.add('message', `message-${turn.role}`);
        el.id = `turn-${turn.index}`;
        el.dataset.status = turn.status || 'done';

        this.renderTurnContent(el, turn);
        container.appendChild(el);
        this.autoScroll();
    }

    // Render turn content based on status
    renderTurnContent(el, turn) {
        const status = turn.status || 'done';
        el.dataset.status = status;
        el.classList.toggle('streaming', !!turn.streaming);
        el.innerHTML = '';

        const content = document.createElement('div');
        content.classList.add('turn-content', 'antigravity-content');

        switch (status) {
            case 'generating':
                content.innerHTML = `
                    <div class="status-indicator generating">
                        <div class="loading-spinner small"></div>
                        <span>Generating...</span>
                    </div>`;
                break;

            case 'thinking':
                content.innerHTML = `
                    <div class="status-indicator thinking">
                        <div class="thinking-dots"><span></span><span></span><span></span></div>
                        <span>Thinking...</span>
                    </div>`;
                break;

            case 'working':
                // Working: show text preview with streaming indicator
                if (turn.html) {
                    content.innerHTML = turn.html;
                } else {
                    content.innerHTML = `<p class="text-muted">${turn.text_preview || 'Working...'}</p>`;
                }
                content.innerHTML += `
                    <div class="status-indicator working">
                        <div class="loading-spinner small"></div>
                        <span>Working...</span>
                    </div>`;
                break;

            case 'done':
            default:
                // Done: use html directly (from notify-user-container or textToHTML)
                content.innerHTML = turn.html || '';
                break;
        }

        el.appendChild(content);
    }

    // ===== State Updates =====
    updateState(data) {
        if (data.model) {
            document.getElementById('model-name').textContent = data.model;
        }
        if (data.mode) {
            document.getElementById('mode-name').textContent = data.mode;
        }
        if (data.status) {
            const chip = document.getElementById('chip-status');
            const name = document.getElementById('status-name');
            name.textContent = data.status;

            chip.classList.remove('active', 'waiting');
            if (data.status === 'Waiting') {
                chip.classList.add('waiting');
            } else if (data.status !== 'Idle') {
                chip.classList.add('active');
            }

            // L4: toggle stop button visibility instead of recreating DOM
            const stopBtn = document.getElementById('btn-stop');
            if (stopBtn) {
                const showStop = ['Thinking', 'Coding'].includes(data.status);
                stopBtn.classList.toggle('hidden', !showStop);
            }
        }
    }

    // ===== Chat Messages =====
    addChatMessage(data) {
        const container = document.getElementById('chat-messages');
        const emptyState = document.getElementById('empty-state');
        if (emptyState) emptyState.remove();

        // M2: update existing message if message_id matches (streaming)
        if (data.message_id) {
            const existing = document.getElementById(`msg-${data.message_id}`);
            if (existing) {
                if (data.role === 'assistant') {
                    existing.innerHTML = this.renderMarkdown(data.content);
                    if (data.streaming) {
                        existing.innerHTML += '<span class="streaming-cursor"></span>';
                    }
                } else {
                    existing.textContent = data.content;
                }
                this.autoScroll();
                return;
            }
        }

        const el = document.createElement('div');
        el.classList.add('message');
        if (data.message_id) el.id = `msg-${data.message_id}`;

        if (data.role === 'user') {
            el.classList.add('message-user');
            el.textContent = data.content;
        } else if (data.role === 'system') {
            el.classList.add('message-system');
            el.textContent = data.content;
        } else {
            el.classList.add('message-assistant');
            el.innerHTML = this.renderMarkdown(data.content);
            if (data.streaming) {
                el.innerHTML += '<span class="streaming-cursor"></span>';
            }
        }

        container.appendChild(el);
        this.autoScroll();
    }

    renderMarkdown(text) {
        if (!text) return '';
        // M1: Extract code blocks first as placeholders to avoid regex conflicts
        const codeBlocks = [];
        let html = text.replace(/```(\w+)?\n([\s\S]*?)```/g, (_, lang, code) => {
            const idx = codeBlocks.length;
            const fileName = this.escapeHtml(lang || 'code');
            codeBlocks.push(`<div class="code-block">
                <div class="code-block-header">
                    <span>📄 ${fileName}</span>
                    <button class="code-block-copy" onclick="navigator.clipboard.writeText(this.closest('.code-block').querySelector('code').textContent)">📋</button>
                </div>
                <pre><code>${this.escapeHtml(code.trim())}</code></pre>
            </div>`);
            return `%%CODEBLOCK_${idx}%%`;
        });
        // Escape remaining HTML to prevent XSS (C1)
        html = this.escapeHtml(html);
        // Inline code (on escaped text)
        html = html.replace(/`([^`]+)`/g, '<code class="inline-code">$1</code>');
        // Bold
        html = html.replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>');
        // Paragraphs
        html = html.split('\n\n').map(p => `<p>${p}</p>`).join('');
        // Restore code blocks
        codeBlocks.forEach((block, i) => {
            html = html.replace(`%%CODEBLOCK_${i}%%`, block);
        });
        return html;
    }

    escapeHtml(str) {
        if (!str) return '';
        const div = document.createElement('div');
        div.textContent = str;
        return div.innerHTML;
    }

    escapeAttr(str) {
        if (!str) return '';
        return str.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/'/g, '&#39;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
    }

    // ===== Interactive Cards =====
    addInteractiveCard(data) {
        const container = document.getElementById('chat-messages');
        const emptyState = document.getElementById('empty-state');
        if (emptyState) emptyState.remove();

        const el = document.createElement('div');
        el.classList.add('message');

        switch (data.type) {
            case 'plan_card':
                el.innerHTML = this.renderPlanCard(data);
                break;
            case 'accept_reject':
                el.innerHTML = this.renderAcceptAllCard(data);
                break;
            case 'progress':
                el.innerHTML = this.renderProgressCard(data);
                break;
            case 'terminal':
                el.innerHTML = this.renderTerminalCard(data);
                break;
            case 'error':
                el.innerHTML = this.renderErrorCard(data);
                break;
            default:
                el.classList.add('message-system');
                el.textContent = data.description || JSON.stringify(data);
        }

        container.appendChild(el);
        this.autoScroll();
    }

    renderPlanCard(data) {
        const aid = this.escapeAttr(data.action_id || '');
        return `
            <div class="card plan">
                <div class="card-title"><span class="icon">📋</span> Implementation Plan</div>
                <div class="card-body">${this.escapeHtml(data.summary)}</div>
                <div class="card-actions">
                    <button class="btn btn-glass" onclick="app.handleAction('review', '${aid}', event)">Open ↗</button>
                    <button class="btn btn-primary" onclick="app.handleAction('proceed', '${aid}', event)">Proceed →</button>
                </div>
            </div>`;
    }

    renderAcceptAllCard(data) {
        const files = data.files || [{ name: data.description || 'files', additions: 0, deletions: 0 }];
        const fileCount = files.length;
        const shown = files.slice(0, 5);
        const extra = fileCount > 5 ? `<div class="file-item file-item-more">and ${fileCount - 5} more files</div>` : '';
        const aid = this.escapeAttr(data.action_id || '');

        return `
            <div class="card changes">
                <div class="card-title"><span class="icon">✏️</span> ${fileCount} file${fileCount > 1 ? 's' : ''} changed</div>
                <ul class="file-list">
                    ${shown.map(f => `
                        <li class="file-item">
                            <span>${this.escapeHtml(f.name)}</span>
                            <span><span class="additions">+${parseInt(f.additions) || 0}</span> <span class="deletions">-${parseInt(f.deletions) || 0}</span></span>
                        </li>
                    `).join('')}
                    ${extra}
                </ul>
                <div class="card-actions">
                    <button class="btn btn-glass" onclick="app.handleAction('view_diff', '${aid}', event)">View Diff ↗</button>
                    <button class="btn btn-success" onclick="app.handleAction('accept', '${aid}', event)">✓ Accept All</button>
                </div>
                <div class="card-actions-secondary">
                    <button class="btn btn-danger btn-reject" onclick="app.handleAction('reject', '${aid}', event)">Reject</button>
                </div>
            </div>`;
    }

    renderProgressCard(data) {
        const pct = Math.min(100, Math.max(0, Math.round((data.progress || 0) * 100)));
        return `
            <div class="card">
                <div class="card-title"><span class="icon">⚡</span> ${this.escapeHtml(data.current_step || 'Working...')}</div>
                <div class="card-body">${this.escapeHtml(data.description)}</div>
                <div class="progress-track"><div class="progress-fill" style="width:${pct}%"></div></div>
            </div>`;
    }

    renderTerminalCard(data) {
        return `
            <div class="card terminal">
                <div class="card-title" onclick="this.closest('.card').querySelector('.terminal-output').classList.toggle('hidden')">
                    <span>■</span> $ ${this.escapeHtml(data.command)} <span class="terminal-chevron">▼</span>
                </div>
                <div class="terminal-output">${this.escapeHtml(data.output || '')}</div>
                ${data.success !== undefined ? `<div class="result-badge ${data.success ? 'success' : 'error'}">${data.success ? '✓ Passed' : '✗ Failed'}</div>` : ''}
            </div>`;
    }

    renderErrorCard(data) {
        const aid = this.escapeAttr(data.action_id || '');
        return `
            <div class="card card-error">
                <div class="card-title"><span class="icon">⚠️</span> Error</div>
                <div class="card-body">${this.escapeHtml(data.message)}</div>
                ${data.can_retry ? `<div class="card-actions"><button class="btn btn-glass" onclick="app.handleAction('retry', '${aid}', event)">Retry ↻</button></div>` : ''}
            </div>`;
    }

    // ===== Actions =====
    async handleAction(action, actionId, evt) {
        // C2: explicit event parameter instead of implicit global
        const btn = evt?.target || document.activeElement;
        const card = btn?.closest?.('.card');

        if (btn) { btn.disabled = true; btn.textContent = '...'; }

        try {
            await this.api(`/${action}`, {
                method: 'POST',
                body: JSON.stringify({ action_id: actionId }),
            });

            // Mark card as completed
            if (card) {
                card.classList.add('completed');
                const result = document.createElement('div');
                result.classList.add('card-result');
                result.classList.add(action === 'reject' ? 'card-result-error' : 'card-result-success');
                result.textContent = action === 'reject' ? '✗ Rejected' : '✓ Done';
                card.appendChild(result);
            }
        } catch (e) {
            if (btn) { btn.disabled = false; btn.textContent = 'Retry'; }
            this.toast(`Action failed: ${e.message}`, 'error');
        }
    }

    // ===== Send Message =====
    async sendMessage() {
        const input = document.getElementById('chat-input');
        const text = input.value.trim();
        if (!text) return;

        input.value = '';
        input.style.height = 'auto';
        this.updateSendButton();

        this.addChatMessage({ role: 'user', content: text });

        try {
            await this.api('/chat', {
                method: 'POST',
                body: JSON.stringify({ text: text }),
            });
        } catch (e) {
            this.addChatMessage({ role: 'system', content: `❌ Failed to send: ${e.message}` });
        }
    }

    async stopGeneration() {
        await this.api('/stop', { method: 'POST' });
        this.toast('Generation stopped', 'info');
    }

    // ===== Chat Scrolling =====
    autoScroll() {
        if (this.isScrolledUp) {
            document.getElementById('new-msg-pill').classList.add('visible');
            return;
        }
        const el = document.getElementById('chat-messages');
        el.scrollTop = el.scrollHeight;
    }

    scrollToBottom() {
        const el = document.getElementById('chat-messages');
        el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
        this.isScrolledUp = false;
        document.getElementById('new-msg-pill').classList.remove('visible');
    }

    // ===== Input =====
    updateSendButton() {
        const btn = document.getElementById('btn-send');
        const input = document.getElementById('chat-input');
        btn.disabled = !input.value.trim();
    }

    autoResizeInput() {
        const input = document.getElementById('chat-input');
        input.style.height = 'auto';
        input.style.height = Math.min(input.scrollHeight, 120) + 'px';
    }

    // ===== Manual Token =====
    showManualTokenInput() {
        const scanStatus = document.getElementById('scan-status');
        scanStatus.innerHTML = `
            <div style="width:100%;max-width:320px;">
                <div style="margin-bottom:12px;color:var(--text-secondary);font-size:13px;text-align:center;">
                    Enter the auth token from your OrbitGravity server
                </div>
                <div class="input-row">
                    <input type="text" id="token-input" placeholder="Paste token here..."
                        style="flex:1;padding:10px 14px;background:var(--bg-glass);border:var(--border-glass);border-radius:var(--radius-md);color:var(--text-primary);font-family:var(--font-mono);font-size:13px;outline:none;">
                    <button class="btn btn-primary" id="btn-token-submit" style="padding:10px 16px;">Connect</button>
                </div>
            </div>
        `;
        document.getElementById('btn-token-submit')?.addEventListener('click', () => {
            const token = document.getElementById('token-input')?.value.trim();
            if (token) {
                this.token = token;
                localStorage.setItem('og_token', token);
                this.startScan();
            }
        });
    }

    // ===== Settings =====
    openSettings() {
        document.getElementById('settings-overlay').classList.add('open');
        document.getElementById('settings-panel').classList.add('open');
        this.updateSettingsInfo();
    }

    closeSettings() {
        document.getElementById('settings-overlay').classList.remove('open');
        document.getElementById('settings-panel').classList.remove('open');
    }

    updateSettingsInfo() {
        // M4: populate dynamic settings data
        const elapsed = Math.floor((Date.now() - this.startTime) / 1000);
        const mins = Math.floor(elapsed / 60);
        const hrs = Math.floor(mins / 60);
        document.getElementById('settings-uptime').textContent =
            hrs > 0 ? `${hrs}h ${mins % 60}m` : `${mins}m ${elapsed % 60}s`;
        document.getElementById('settings-cdp').textContent = this._cdpEndpoint || location.host;

        // Measure latency via a lightweight API call
        const t0 = performance.now();
        this.api('/health').then(() => {
            const latency = Math.round(performance.now() - t0);
            document.getElementById('settings-latency').textContent = `${latency}ms`;
        }).catch(() => {
            document.getElementById('settings-latency').textContent = '—';
        });
    }

    // ===== Toast =====
    toast(message, level = 'info') {
        const container = document.getElementById('toast-container');
        const toast = document.createElement('div');
        toast.classList.add('toast', level);
        toast.textContent = message;
        container.appendChild(toast);
        setTimeout(() => {
            toast.style.opacity = '0';
            toast.style.transition = 'opacity 0.3s ease';
            setTimeout(() => toast.remove(), 300);
        }, 3000);
    }

    // ===== Event Binding =====
    bindEvents() {
        // Send
        document.getElementById('btn-send')?.addEventListener('click', () => this.sendMessage());
        document.getElementById('chat-input')?.addEventListener('input', () => {
            this.updateSendButton();
            this.autoResizeInput();
        });
        document.getElementById('chat-input')?.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                this.sendMessage();
            }
        });

        // Stop button
        document.getElementById('btn-stop')?.addEventListener('click', () => this.stopGeneration());

        // Chat scroll tracking
        document.getElementById('chat-messages')?.addEventListener('scroll', (e) => {
            const el = e.target;
            const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 50;
            this.isScrolledUp = !atBottom;
            if (atBottom) {
                document.getElementById('new-msg-pill').classList.remove('visible');
            }
        });
        document.getElementById('new-msg-pill')?.addEventListener('click', () => this.scrollToBottom());

        // Settings
        document.getElementById('btn-settings')?.addEventListener('click', () => this.openSettings());
        document.getElementById('btn-settings-close')?.addEventListener('click', () => this.closeSettings());
        document.getElementById('settings-overlay')?.addEventListener('click', () => this.closeSettings());

        // Disconnect
        document.getElementById('btn-disconnect')?.addEventListener('click', async () => {
            await this.api('/disconnect', { method: 'POST' });
            this.connected = false;
            if (this.ws) { this.ws.close(); this.ws = null; }
            this.closeSettings();
            this.startScan();
        });

        // Switch workspace
        document.getElementById('btn-switch')?.addEventListener('click', () => {
            this.closeSettings();
            this.startScan();
        });

        // Rescan
        document.getElementById('btn-rescan')?.addEventListener('click', (e) => {
            e.preventDefault();
            this.startScan();
        });

        // Manual token
        document.getElementById('btn-manual')?.addEventListener('click', (e) => {
            e.preventDefault();
            this.showManualTokenInput();
        });
    }
}

// Initialize
const app = new OrbitGravity();

// Global error boundary
window.addEventListener('unhandledrejection', (e) => {
    console.error('Unhandled rejection:', e.reason);
});
window.addEventListener('error', (e) => {
    console.error('Uncaught error:', e.error);
});
