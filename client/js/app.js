/**
 * Orbit — Antigravity Remote Control
 * Main application logic
 */

class OrbitApp {
    constructor() {
        this.ws = null;
        this.token = null;
        this.connected = false;
        this.init();
    }

    init() {
        // Extract token from URL or localStorage
        const params = new URLSearchParams(window.location.search);
        this.token = params.get('token') || localStorage.getItem('orbit_token');

        if (this.token) {
            localStorage.setItem('orbit_token', this.token);
            // Clean URL
            if (params.has('token')) {
                window.history.replaceState({}, '', '/');
            }
        }

        // Auto-resize textarea
        const input = document.getElementById('chat-input');
        if (input) {
            input.addEventListener('input', () => {
                input.style.height = 'auto';
                input.style.height = Math.min(input.scrollHeight, 120) + 'px';
            });
            input.addEventListener('keydown', (e) => {
                if (e.key === 'Enter' && !e.shiftKey) {
                    e.preventDefault();
                    this.sendMessage();
                }
            });
        }

        // Start scanning for windows
        this.scanWindows();
    }

    // ===== API Helpers =====

    async api(endpoint, options = {}) {
        const headers = { 'Content-Type': 'application/json' };
        if (this.token) headers['Authorization'] = `Bearer ${this.token}`;
        try {
            const res = await fetch(`/api${endpoint}`, { ...options, headers });
            if (res.status === 401) {
                console.error('Auth failed — token invalid or missing');
                localStorage.removeItem('orbit_token');
                this.showScreen('screen-connect');
                return { error: 'unauthorized' };
            }
            return res.json();
        } catch (e) {
            console.error(`API ${endpoint} failed:`, e);
            return { error: e.message };
        }
    }

    // ===== Connection =====

    async scanWindows() {
        const statusEl = document.getElementById('connect-status');
        const listEl = document.getElementById('windows-list');
        const errorEl = document.getElementById('connect-error');

        statusEl.classList.remove('hidden');
        errorEl.classList.add('hidden');
        listEl.innerHTML = '';

        try {
            const data = await this.api('/windows');

            if (!data.cdp_available || data.windows.length === 0) {
                statusEl.classList.add('hidden');
                errorEl.classList.remove('hidden');
                return;
            }

            statusEl.innerHTML = `
                <div class="status-dot connected"></div>
                <span>Found ${data.windows.length} Antigravity window${data.windows.length > 1 ? 's' : ''}</span>
            `;

            data.windows.forEach(w => {
                const card = document.createElement('div');
                card.className = 'window-card';
                card.onclick = () => this.connectToWindow(w.id);
                card.innerHTML = `
                    <span class="icon">⚡</span>
                    <div class="info">
                        <div class="project">${w.project || 'Antigravity'}</div>
                        <div class="title">${w.title}</div>
                    </div>
                    <span class="arrow">→</span>
                `;
                listEl.appendChild(card);
            });

        } catch (e) {
            statusEl.classList.add('hidden');
            errorEl.classList.remove('hidden');
            console.error('Scan failed:', e);
        }
    }

    async connectToWindow(targetId) {
        try {
            const data = await this.api('/connect', {
                method: 'POST',
                body: JSON.stringify({ target_id: targetId }),
            });

            if (data.ok) {
                this.connected = true;
                document.getElementById('project-name').textContent = data.project || data.title || 'Antigravity';
                this.showScreen('screen-chat');
                this.connectWebSocket();
            }
        } catch (e) {
            console.error('Connect failed:', e);
        }
    }

    // ===== WebSocket =====

    connectWebSocket() {
        const protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
        const wsUrl = `${protocol}//${location.host}/ws?token=${this.token}`;

        this.ws = new WebSocket(wsUrl);

        this.ws.onopen = () => {
            console.log('✅ WebSocket connected');
        };

        this.ws.onmessage = (e) => {
            try {
                const msg = JSON.parse(e.data);
                this.handleEvent(msg);
            } catch (err) {
                console.warn('Invalid WS message:', e.data);
            }
        };

        this.ws.onclose = () => {
            console.log('WebSocket closed, reconnecting in 3s...');
            setTimeout(() => this.connectWebSocket(), 3000);
        };

        this.ws.onerror = (e) => {
            console.error('WebSocket error:', e);
        };
    }

    handleEvent(msg) {
        switch (msg.type) {
            case 'state_update':
                this.updateState(msg.data);
                break;
            case 'chat_message':
                this.addChatMessage(msg.data);
                break;
            case 'connection':
                this.updateConnectionStatus(msg.data);
                break;
            case 'action_required':
                this.showActionButtons(msg.data);
                break;
            default:
                console.log('Unknown event:', msg.type, msg.data);
        }
    }

    // ===== State Updates =====

    updateState(data) {
        if (data.model) document.getElementById('state-model').textContent = data.model;
        if (data.mode) document.getElementById('state-mode').textContent = data.mode;
        if (data.status) document.getElementById('state-status').textContent = data.status;
    }

    updateConnectionStatus(data) {
        const dot = document.querySelector('#connection-indicator .status-dot');
        if (data.status === 'connected') {
            dot.className = 'status-dot connected';
        } else {
            dot.className = 'status-dot disconnected';
        }
    }

    // ===== Chat =====

    addChatMessage(data) {
        const container = document.getElementById('chat-messages');

        // Remove empty state
        const empty = container.querySelector('.empty-state');
        if (empty) empty.remove();

        const msg = document.createElement('div');
        msg.className = `message message-${data.role || 'assistant'}`;
        msg.textContent = data.content || '';
        container.appendChild(msg);
        container.scrollTop = container.scrollHeight;
    }

    async sendMessage() {
        const input = document.getElementById('chat-input');
        const text = input.value.trim();
        if (!text) return;

        // Show user message locally
        this.addChatMessage({ role: 'user', content: text });
        input.value = '';
        input.style.height = 'auto';

        try {
            await this.api('/chat', {
                method: 'POST',
                body: JSON.stringify({ message: text }),
            });
        } catch (e) {
            // M5 fix: show error in chat instead of silent console.error
            this.addChatMessage({ role: 'system', content: `❌ Failed to send: ${e.message}` });
        }
    }

    // ===== Actions =====

    showActionButtons(data) {
        document.getElementById('btn-accept').classList.remove('hidden');
        document.getElementById('btn-reject').classList.remove('hidden');
    }

    async acceptAction() {
        await this.api('/accept', { method: 'POST' });
        this.hideActionButtons();
    }

    async rejectAction() {
        await this.api('/reject', { method: 'POST' });
        this.hideActionButtons();
    }

    async stopGeneration() {
        await this.api('/stop', { method: 'POST' });
    }

    hideActionButtons() {
        document.getElementById('btn-accept').classList.add('hidden');
        document.getElementById('btn-reject').classList.add('hidden');
    }

    // ===== Navigation =====

    showScreen(id) {
        document.querySelectorAll('.screen').forEach(s => s.classList.remove('active'));
        document.getElementById(id).classList.add('active');
    }
}

// Initialize
const app = new OrbitApp();

// L6 fix: Global error boundary
window.addEventListener('unhandledrejection', (e) => {
    console.error('Unhandled promise rejection:', e.reason);
});
window.addEventListener('error', (e) => {
    console.error('Uncaught error:', e.error);
});
