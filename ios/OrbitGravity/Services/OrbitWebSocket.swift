import Foundation

/// WebSocket client for real-time Orbit updates
@Observable
final class OrbitWebSocket {
    var isConnected = false

    // Callbacks
    var onStateUpdate: ((AgentPhase, String?, String?) -> Void)?
    var onHistory: ([[String: Any]]) -> Void = { _ in }
    var onCompletedResponse: (([String: Any]) -> Void)?

    private var webSocketTask: URLSessionWebSocketTask?
    private var server: OrbitServer?
    private var shouldReconnect = false
    private var reconnectTask: Task<Void, Never>?

    func connect(to server: OrbitServer) {
        self.server = server
        shouldReconnect = true
        doConnect()
    }

    func disconnect() {
        shouldReconnect = false
        reconnectTask?.cancel()
        webSocketTask?.cancel(with: .normalClosure, reason: nil)
        webSocketTask = nil
        isConnected = false
    }

    private func doConnect() {
        guard let server, let url = URL(string: server.wsURL) else { return }

        let session = URLSession(configuration: .default)
        let task = session.webSocketTask(with: url)
        webSocketTask = task
        task.resume()

        isConnected = true
        listen()
    }

    private func listen() {
        webSocketTask?.receive { [weak self] result in
            switch result {
            case .success(let message):
                switch message {
                case .string(let text):
                    self?.handleMessage(text)
                default:
                    break
                }
                self?.listen() // Continue listening
            case .failure:
                Task { @MainActor in
                    self?.isConnected = false
                    self?.scheduleReconnect()
                }
            }
        }
    }

    private func handleMessage(_ text: String) {
        guard let data = text.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let type = json["type"] as? String,
              let msgData = json["data"] as? [String: Any] else { return }

        Task { @MainActor in
            switch type {
            case "state_update":
                let phaseStr = msgData["phase"] as? String ?? "idle"
                let phase = AgentPhase(rawValue: phaseStr) ?? .idle
                let model = msgData["model"] as? String
                let statusText = msgData["status_text"] as? String
                onStateUpdate?(phase, model, statusText)

            case "history":
                if let turns = msgData["turns"] as? [[String: Any]] {
                    onHistory(turns)
                }

            case "completed_response":
                onCompletedResponse?(msgData)

            default:
                break
            }
        }
    }

    private func scheduleReconnect() {
        guard shouldReconnect else { return }
        reconnectTask?.cancel()
        reconnectTask = Task {
            try? await Task.sleep(for: .seconds(3))
            guard !Task.isCancelled, shouldReconnect else { return }
            await MainActor.run { doConnect() }
        }
    }
}
