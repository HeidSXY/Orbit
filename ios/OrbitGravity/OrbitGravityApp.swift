import SwiftUI

@main
struct OrbitGravityApp: App {
    @State private var appState = AppViewModel()

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environment(appState)
                .preferredColorScheme(.dark)
        }
    }
}

/// Root navigation — manages which screen is shown
struct ContentView: View {
    @Environment(AppViewModel.self) var vm

    var body: some View {
        ZStack {
            LinearGradient.orbitBackground
                .ignoresSafeArea()

            switch vm.screen {
            case .connect:
                ConnectView()
            case .scanning:
                ScanView()
            case .windows:
                WindowListView()
            case .chat:
                ChatView()
            }
        }
        .animation(.easeInOut(duration: 0.3), value: vm.screen)
    }
}

enum AppScreen: Equatable {
    case connect
    case scanning
    case windows
    case chat
}

// MARK: - Unified timeline item for interleaved display (P1-6 fix)
enum ChatItem: Identifiable {
    case sent(SentMessage)
    case turn(ChatTurn)

    var id: String {
        switch self {
        case .sent(let msg): "sent-\(msg.id.uuidString)"
        case .turn(let turn): "turn-\(turn.id)"
        }
    }

    var timestamp: Date {
        switch self {
        case .sent(let msg): msg.timestamp
        case .turn(let turn): turn.parsedDate ?? .distantPast
        }
    }
}

// MARK: - App ViewModel (central state)
@Observable @MainActor
final class AppViewModel {
    var screen: AppScreen = .connect
    var server: OrbitServer?
    var projectName = "—"

    // Agent state
    var phase: AgentPhase = .idle
    var model: String?
    var statusText: String?

    // Chat
    var turns: [ChatTurn] = []
    var sentMessages: [SentMessage] = []
    var showEmptyState = true

    // P1-6 fix: interleaved timeline
    var chatItems: [ChatItem] {
        let sentItems = sentMessages.map { ChatItem.sent($0) }
        let turnItems = turns.map { ChatItem.turn($0) }
        return (sentItems + turnItems).sorted { $0.timestamp < $1.timestamp }
    }

    // Windows
    var windows: [AntigravityWindow] = []
    var scanRetries = 0
    private var scanTask: Task<Void, Never>? // P0-4 fix: cancellable

    // Connection
    var isWsConnected = false
    var showReconnectBanner = false // P1-7 fix

    // Settings
    var showSettings = false

    // Artifact
    var showArtifact = false
    var artifactTitle = ""
    var artifactHtml = ""

    // Toast — P1-8 fix: cancellable timer
    var toastMessage: String?
    var toastType: ToastType = .info
    private var toastTask: Task<Void, Never>?

    // Saved servers — cached (P2-10 fix)
    private var _savedServers: [OrbitServer]?
    var savedServers: [OrbitServer] {
        get {
            if let cached = _savedServers { return cached }
            guard let data = UserDefaults.standard.data(forKey: "saved_servers"),
                  let servers = try? JSONDecoder().decode([OrbitServer].self, from: data)
            else { return [] }
            _savedServers = servers
            return servers
        }
        set {
            _savedServers = newValue
            if let data = try? JSONEncoder().encode(newValue) {
                UserDefaults.standard.set(data, forKey: "saved_servers")
            }
        }
    }

    // Networking
    var api: OrbitAPI?
    let ws = OrbitWebSocket()

    init() {
        setupWebSocket()
    }

    func setupWebSocket() {
        ws.onStateUpdate = { [weak self] phase, model, statusText in
            self?.phase = phase
            self?.model = model
            self?.statusText = statusText
        }

        ws.onHistory = { [weak self] turnDicts in
            guard let self else { return }
            self.turns = turnDicts.map { ChatTurn(from: $0) }
            if !self.turns.isEmpty { self.showEmptyState = false }
        }

        ws.onCompletedResponse = { [weak self] data in
            guard let self else { return }
            let turn = ChatTurn(from: data, isLive: (data["phase"] as? String) == "Working")
            let phaseStr = data["phase"] as? String ?? "Idle"

            if phaseStr == "Working" {
                if let idx = self.turns.firstIndex(where: { $0.isLive }) {
                    self.turns[idx] = turn
                } else {
                    self.turns.append(turn)
                }
            } else {
                if let idx = self.turns.firstIndex(where: { $0.isLive }) {
                    var finalTurn = turn
                    finalTurn.isLive = false
                    self.turns[idx] = finalTurn
                } else {
                    let newPreview = String(turn.textPreview.prefix(50))
                    let isDuplicate = newPreview.count > 10 && self.turns.contains {
                        String($0.textPreview.prefix(50)) == newPreview
                    }
                    if !isDuplicate {
                        self.turns.append(turn)
                    }
                }
            }
            self.showEmptyState = false
        }

        // P1-7 fix: reconnect banner linked to WebSocket state
        ws.onConnectionChange = { [weak self] connected in
            self?.isWsConnected = connected
            self?.showReconnectBanner = !connected
        }
    }

    // MARK: - Actions

    func connectToServer(_ server: OrbitServer) {
        self.server = server
        self.api = OrbitAPI(server: server)

        var servers = savedServers.filter { $0.url != server.url }
        var s = server
        s.lastConnected = Date()
        servers.insert(s, at: 0)
        if servers.count > 5 { servers = Array(servers.prefix(5)) }
        savedServers = servers

        screen = .scanning
        startScan()
    }

    func startScan() {
        // P0-4 fix: cancel previous scan
        scanTask?.cancel()
        scanRetries = 0
        screen = .scanning
        scanTask = Task { await doScan() }
    }

    private func doScan() async {
        guard let api else { return }
        // P0-4 fix: check cancellation
        guard !Task.isCancelled else { return }

        do {
            let wins = try await api.listWindows()
            guard !Task.isCancelled else { return }
            await MainActor.run {
                if !wins.isEmpty {
                    windows = wins
                    screen = .windows
                } else if scanRetries < 10, screen == .scanning {
                    scanRetries += 1
                    // P0-4 fix: recursive via cancellable task, with screen guard
                    scanTask = Task {
                        try? await Task.sleep(for: .seconds(2))
                        guard !Task.isCancelled else { return }
                        await doScan()
                    }
                }
            }
        } catch {
            guard !Task.isCancelled else { return }
            await MainActor.run {
                showToast("Connection failed: \(error.localizedDescription)", .error)
                screen = .connect
            }
        }
    }

    // P1-5 fix: all Task bodies wrapped in do/catch
    func connectToWindow(_ window: AntigravityWindow) {
        guard let api else { return }
        screen = .scanning
        Task {
            do {
                let result = try await api.connectToWindow(targetId: window.id)
                await MainActor.run {
                    if result.ok {
                        projectName = String(result.title.prefix(30))
                        screen = .chat
                        showReconnectBanner = false
                        if let server { ws.connect(to: server) }
                        phase = .idle
                        hapticNotify(.success)
                        showToast("Connected!", .success)
                    } else {
                        showToast("Connection failed", .error)
                        startScan()
                    }
                }
            } catch {
                await MainActor.run {
                    showToast("Connect error: \(error.localizedDescription)", .error)
                    startScan()
                }
            }
        }
    }

    func sendMessage(_ text: String) {
        guard let api else { return }
        showEmptyState = false
        sentMessages.append(SentMessage(text: text))
        haptic(.light)

        Task {
            do {
                let ok = try await api.sendMessage(text)
                await MainActor.run {
                    showToast(ok ? "Message sent" : "Send failed", ok ? .success : .error)
                }
            } catch {
                await MainActor.run {
                    showToast("Send error: \(error.localizedDescription)", .error)
                }
            }
        }
    }

    func doAccept() {
        guard let api else { return }
        haptic(.medium)
        Task {
            do {
                let ok = try await api.accept()
                await MainActor.run {
                    showToast(ok ? "Accepted" : "Accept failed", ok ? .success : .error)
                }
            } catch {
                await MainActor.run {
                    showToast("Accept error: \(error.localizedDescription)", .error)
                }
            }
        }
    }

    func doReject() {
        guard let api else { return }
        haptic(.medium)
        Task {
            do {
                let ok = try await api.reject()
                await MainActor.run {
                    showToast(ok ? "Rejected" : "Reject failed", ok ? .success : .error)
                }
            } catch {
                await MainActor.run {
                    showToast("Reject error: \(error.localizedDescription)", .error)
                }
            }
        }
    }

    func doStop() {
        guard let api else { return }
        haptic(.heavy)
        Task {
            do {
                let ok = try await api.stop()
                await MainActor.run {
                    showToast(ok ? "Stopped" : "Stop failed", ok ? .success : .error)
                }
            } catch {
                await MainActor.run {
                    showToast("Stop error: \(error.localizedDescription)", .error)
                }
            }
        }
    }

    // Proceed button bridge (missing feature fix)
    func clickProceed() {
        guard let api else { return }
        haptic(.light)
        Task {
            do {
                let ok = try await api.clickButton("Proceed")
                await MainActor.run {
                    showToast(ok ? "✅ Proceed clicked" : "Proceed failed", ok ? .success : .error)
                }
            } catch {
                await MainActor.run {
                    showToast("Proceed error: \(error.localizedDescription)", .error)
                }
            }
        }
    }

    func openArtifact(title: String) {
        guard let api else { return }
        Task {
            do {
                let result = try await api.getArtifact(title: title)
                await MainActor.run {
                    if result.ok {
                        artifactTitle = result.title
                        artifactHtml = result.html
                        showArtifact = true
                    } else {
                        showToast("Failed to load artifact", .error)
                    }
                }
            } catch {
                await MainActor.run {
                    showToast("Artifact error: \(error.localizedDescription)", .error)
                }
            }
        }
    }

    func disconnectAndReset() {
        scanTask?.cancel()
        ws.disconnect()
        turns = []
        sentMessages = []
        showEmptyState = true
        showReconnectBanner = false
        screen = .connect
    }

    func switchWorkspace() {
        scanTask?.cancel()
        ws.disconnect()
        turns = []
        sentMessages = []
        showEmptyState = true
        showSettings = false
        showReconnectBanner = false
        startScan()
    }

    // P1-8 fix: cancellable toast timer
    func showToast(_ message: String, _ type: ToastType) {
        toastTask?.cancel()
        toastMessage = message
        toastType = type
        toastTask = Task {
            try? await Task.sleep(for: .seconds(2.5))
            guard !Task.isCancelled else { return }
            await MainActor.run { toastMessage = nil }
        }
    }

    // Haptic feedback (missing feature)
    func haptic(_ style: UIImpactFeedbackGenerator.FeedbackStyle) {
        UIImpactFeedbackGenerator(style: style).impactOccurred()
    }

    func hapticNotify(_ type: UINotificationFeedbackGenerator.FeedbackType) {
        UINotificationFeedbackGenerator().notificationOccurred(type)
    }
}

enum ToastType {
    case info, success, error
}
