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

// MARK: - App ViewModel (central state)
@Observable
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

    // Windows
    var windows: [AntigravityWindow] = []
    var scanRetries = 0

    // Connection
    var isWsConnected = false
    var showReconnectBanner = false

    // Settings
    var showSettings = false

    // Artifact
    var showArtifact = false
    var artifactTitle = ""
    var artifactHtml = ""

    // Toast
    var toastMessage: String?
    var toastType: ToastType = .info

    // Saved servers
    var savedServers: [OrbitServer] {
        get {
            guard let data = UserDefaults.standard.data(forKey: "saved_servers"),
                  let servers = try? JSONDecoder().decode([OrbitServer].self, from: data)
            else { return [] }
            return servers
        }
        set {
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
                // Update or create live card
                if let idx = self.turns.firstIndex(where: { $0.isLive }) {
                    self.turns[idx] = turn
                } else {
                    self.turns.append(turn)
                }
            } else {
                // Finalize — replace live card or append
                if let idx = self.turns.firstIndex(where: { $0.isLive }) {
                    var finalTurn = turn
                    finalTurn.isLive = false
                    self.turns[idx] = finalTurn
                } else {
                    // Check for duplicates
                    let newPreview = String((turn.textPreview).prefix(50))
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
    }

    // MARK: - Actions

    func connectToServer(_ server: OrbitServer) {
        self.server = server
        self.api = OrbitAPI(server: server)

        // Save to recents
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
        scanRetries = 0
        screen = .scanning
        Task { await doScan() }
    }

    private func doScan() async {
        guard let api else { return }
        do {
            let wins = try await api.listWindows()
            await MainActor.run {
                if !wins.isEmpty {
                    windows = wins
                    screen = .windows
                } else if scanRetries < 10 {
                    scanRetries += 1
                    Task {
                        try? await Task.sleep(for: .seconds(2))
                        await doScan()
                    }
                }
            }
        } catch {
            await MainActor.run {
                showToast("Connection failed: \(error.localizedDescription)", .error)
                screen = .connect
            }
        }
    }

    func connectToWindow(_ window: AntigravityWindow) {
        guard let api else { return }
        screen = .scanning
        Task {
            let result = try await api.connectToWindow(targetId: window.id)
            await MainActor.run {
                if result.ok {
                    projectName = String(result.title.prefix(30))
                    screen = .chat
                    if let server { ws.connect(to: server) }
                    phase = .idle
                    showToast("Connected!", .success)
                } else {
                    showToast("Connection failed", .error)
                    startScan()
                }
            }
        }
    }

    func sendMessage(_ text: String) {
        guard let api else { return }
        showEmptyState = false
        sentMessages.append(SentMessage(text: text))

        Task {
            let ok = try await api.sendMessage(text)
            await MainActor.run {
                showToast(ok ? "Message sent" : "Send failed", ok ? .success : .error)
            }
        }
    }

    func doAccept() {
        guard let api else { return }
        Task {
            let ok = try await api.accept()
            await MainActor.run {
                showToast(ok ? "Accepted" : "Accept failed", ok ? .success : .error)
            }
        }
    }

    func doReject() {
        guard let api else { return }
        Task {
            let ok = try await api.reject()
            await MainActor.run {
                showToast(ok ? "Rejected" : "Reject failed", ok ? .success : .error)
            }
        }
    }

    func doStop() {
        guard let api else { return }
        Task {
            let ok = try await api.stop()
            await MainActor.run {
                showToast(ok ? "Stopped" : "Stop failed", ok ? .success : .error)
            }
        }
    }

    func openArtifact(title: String) {
        guard let api else { return }
        Task {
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
        }
    }

    func disconnectAndReset() {
        ws.disconnect()
        turns = []
        sentMessages = []
        showEmptyState = true
        screen = .connect
    }

    func switchWorkspace() {
        ws.disconnect()
        turns = []
        sentMessages = []
        showEmptyState = true
        showSettings = false
        startScan()
    }

    func showToast(_ message: String, _ type: ToastType) {
        toastMessage = message
        toastType = type
        Task {
            try? await Task.sleep(for: .seconds(2.5))
            await MainActor.run { toastMessage = nil }
        }
    }
}

enum ToastType {
    case info, success, error
}
