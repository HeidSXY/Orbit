import SwiftUI

/// Server connection setup screen — unique to the app (web version doesn't need this)
struct ConnectView: View {
    @Environment(AppViewModel.self) var vm
    @State private var url = ""
    @State private var token = ""
    @State private var isChecking = false
    @State private var error: String?

    var body: some View {
        VStack(spacing: 32) {
            Spacer()

            // Logo
            VStack(spacing: 8) {
                Text("🪐")
                    .font(.system(size: 48))
                Text("OrbitGravity")
                    .font(.system(size: 28, weight: .bold))
                    .foregroundStyle(Color.textPrimary)
                Text("Antigravity Remote Control")
                    .font(.system(size: 14))
                    .foregroundStyle(Color.textSecondary)
            }

            // Input fields
            VStack(spacing: 16) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Server URL")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Color.textSecondary)
                    TextField("https://your-server.trycloudflare.com", text: $url)
                        .textFieldStyle(.plain)
                        .font(.system(size: 15))
                        .padding(12)
                        .glassBackground()
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .keyboardType(.URL)
                }

                VStack(alignment: .leading, spacing: 6) {
                    Text("Token")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Color.textSecondary)
                    SecureField("Authentication token", text: $token)
                        .textFieldStyle(.plain)
                        .font(.system(size: 15, design: .monospaced))
                        .padding(12)
                        .glassBackground()
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                }
            }
            .padding(.horizontal, 24)

            if let error {
                Text(error)
                    .font(.system(size: 13))
                    .foregroundStyle(Color.error)
                    .padding(.horizontal, 24)
            }

            // Connect button
            Button {
                connect()
            } label: {
                HStack(spacing: 8) {
                    if isChecking {
                        ProgressView()
                            .tint(.white)
                            .scaleEffect(0.8)
                    }
                    Text(isChecking ? "Connecting..." : "Connect")
                        .font(.system(size: 16, weight: .semibold))
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 14)
                .background(
                    LinearGradient(
                        colors: [.accentPurple, .accentLavender],
                        startPoint: .leading,
                        endPoint: .trailing
                    )
                )
                .clipShape(RoundedRectangle(cornerRadius: 12))
            }
            .disabled(url.isEmpty || token.isEmpty || isChecking)
            .opacity(url.isEmpty || token.isEmpty ? 0.5 : 1)
            .padding(.horizontal, 24)

            // Recent servers
            if !vm.savedServers.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Recent")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Color.textMuted)

                    ForEach(vm.savedServers) { server in
                        Button {
                            url = server.url
                            token = server.token
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(server.name ?? server.url)
                                        .font(.system(size: 13, weight: .medium))
                                        .foregroundStyle(Color.textPrimary)
                                    Text(server.url)
                                        .font(.system(size: 11, design: .monospaced))
                                        .foregroundStyle(Color.textMuted)
                                        .lineLimit(1)
                                }
                                Spacer()
                                Image(systemName: "arrow.right.circle")
                                    .foregroundStyle(Color.accentPurple)
                            }
                            .padding(12)
                            .glassBackground()
                        }
                    }
                }
                .padding(.horizontal, 24)
            }

            Spacer()

            Text("v0.1.0")
                .font(.system(size: 11))
                .foregroundStyle(Color.textMuted)
                .padding(.bottom, 8)
        }
    }

    private func connect() {
        error = nil
        let cleanURL = url.trimmingCharacters(in: .whitespacesAndNewlines)
            .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let server = OrbitServer(url: cleanURL, token: token.trimmingCharacters(in: .whitespaces))
        isChecking = true

        Task {
            let api = OrbitAPI(server: server)
            do {
                let ok = try await api.healthCheck()
                await MainActor.run {
                    isChecking = false
                    if ok {
                        vm.connectToServer(server)
                    } else {
                        error = "Server responded but health check failed"
                    }
                }
            } catch {
                await MainActor.run {
                    isChecking = false
                    self.error = "Cannot reach server: \(error.localizedDescription)"
                }
            }
        }
    }
}
