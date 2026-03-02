import SwiftUI

/// Main chat interface — matches the web screen-chat
struct ChatView: View {
    @Environment(AppViewModel.self) var vm
    @State private var inputText = ""
    @FocusState private var inputFocused: Bool

    var body: some View {
        VStack(spacing: 0) {
            // Top bar
            topBar

            // Phase bar
            PhaseBarView(phase: vm.phase, model: vm.model, statusText: vm.statusText)

            // Reconnect banner
            if vm.showReconnectBanner {
                Text("Connection lost · Reconnecting...")
                    .font(.system(size: 12))
                    .foregroundStyle(Color(hex: 0xfca5a5))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                    .background(Color.error.opacity(0.2))
            }

            // Chat messages
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 12) {
                        if vm.showEmptyState && vm.turns.isEmpty && vm.sentMessages.isEmpty {
                            emptyState
                        }

                        // Interleave sent messages and responses
                        ForEach(vm.sentMessages) { msg in
                            sentBubble(msg.text)
                                .id("sent-\(msg.id)")
                        }

                        ForEach(vm.turns) { turn in
                            ResponseCardView(turn: turn)
                                .id("turn-\(turn.id)")
                        }
                    }
                    .padding(16)
                }
                .onChange(of: vm.turns.count) {
                    if let last = vm.turns.last {
                        withAnimation {
                            proxy.scrollTo("turn-\(last.id)", anchor: .bottom)
                        }
                    }
                }
            }

            // Action bar
            actionBar
        }
        .sheet(isPresented: Binding(
            get: { vm.showSettings },
            set: { vm.showSettings = $0 }
        )) {
            SettingsView()
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
        }
        .sheet(isPresented: Binding(
            get: { vm.showArtifact },
            set: { vm.showArtifact = $0 }
        )) {
            ArtifactModalView()
        }
        // Toast overlay
        .overlay(alignment: .top) {
            if let msg = vm.toastMessage {
                toastBanner(msg, vm.toastType)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .animation(.spring(duration: 0.3), value: vm.toastMessage != nil)
    }

    // MARK: - Top bar

    private var topBar: some View {
        HStack {
            HStack(spacing: 8) {
                Text("🪐")
                    .font(.system(size: 20))
                Text(vm.projectName)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Color.textSecondary)
                    .lineLimit(1)
            }
            Spacer()
            HStack(spacing: 8) {
                Circle()
                    .fill(vm.ws.isConnected ? Color.success : Color.error)
                    .frame(width: 8, height: 8)
                Button { vm.showSettings = true } label: {
                    Text("⚙")
                        .font(.system(size: 18))
                        .foregroundStyle(Color.textSecondary)
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(Color.black.opacity(0.3))
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(Color.white.opacity(0.06))
                .frame(height: 1)
        }
    }

    // MARK: - Empty state

    private var emptyState: some View {
        VStack(spacing: 12) {
            Text("🪐")
                .font(.system(size: 36))
            Text("Connected to Antigravity.\nAI responses will appear here when completed.")
                .font(.system(size: 14))
                .foregroundStyle(Color.textSecondary)
                .multilineTextAlignment(.center)
        }
        .padding(.vertical, 60)
    }

    // MARK: - Sent message bubble

    private func sentBubble(_ text: String) -> some View {
        HStack {
            Spacer(minLength: 60)
            Text(text)
                .font(.system(size: 14))
                .foregroundStyle(Color.textPrimary)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(Color.accentPurple.opacity(0.3))
                .clipShape(RoundedRectangle(cornerRadius: 16))
                .overlay(
                    RoundedRectangle(cornerRadius: 16)
                        .stroke(Color.accentPurple.opacity(0.4), lineWidth: 1)
                )
        }
    }

    // MARK: - Action bar

    private var actionBar: some View {
        VStack(spacing: 8) {
            // Context action buttons
            HStack(spacing: 8) {
                if vm.phase == .needs_action {
                    Button { vm.doAccept() } label: {
                        Label("Accept", systemImage: "checkmark")
                            .font(.system(size: 13, weight: .semibold))
                    }
                    .buttonStyle(ActionButtonStyle(color: .success))

                    Button { vm.doReject() } label: {
                        Label("Reject", systemImage: "xmark")
                            .font(.system(size: 13, weight: .semibold))
                    }
                    .buttonStyle(ActionButtonStyle(color: .error))
                }

                if vm.phase == .working {
                    Button { vm.doStop() } label: {
                        Label("Stop", systemImage: "stop.fill")
                            .font(.system(size: 13, weight: .semibold))
                    }
                    .buttonStyle(ActionButtonStyle(color: .error))
                }
            }
            .padding(.horizontal, 16)
            .frame(maxWidth: .infinity, alignment: .leading)

            // Input row
            HStack(spacing: 8) {
                TextField("Send a message...", text: $inputText, axis: .vertical)
                    .lineLimit(1...4)
                    .font(.system(size: 15))
                    .padding(10)
                    .glassBackground()
                    .focused($inputFocused)
                    .onSubmit { send() }

                Button { send() } label: {
                    Image(systemName: "arrow.up")
                        .font(.system(size: 16, weight: .bold))
                        .foregroundStyle(.white)
                        .frame(width: 36, height: 36)
                        .background(
                            inputText.trimmingCharacters(in: .whitespaces).isEmpty
                            ? Color.accentPurple.opacity(0.3)
                            : Color.accentPurple
                        )
                        .clipShape(Circle())
                }
                .disabled(inputText.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 8)
        }
        .padding(.top, 8)
        .background(Color.black.opacity(0.2))
    }

    private func send() {
        let text = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        inputText = ""
        inputFocused = false
        vm.sendMessage(text)
    }

    // MARK: - Toast

    private func toastBanner(_ message: String, _ type: ToastType) -> some View {
        Text(message)
            .font(.system(size: 13, weight: .medium))
            .foregroundStyle(.white)
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(
                Group {
                    switch type {
                    case .success: Color.success.opacity(0.9)
                    case .error: Color.error.opacity(0.9)
                    case .info: Color.accentPurple.opacity(0.9)
                    }
                }
            )
            .clipShape(Capsule())
            .shadow(color: .black.opacity(0.3), radius: 8, y: 4)
            .padding(.top, 8)
    }
}

// MARK: - Action button style
struct ActionButtonStyle: ButtonStyle {
    let color: Color

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(color)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(color.opacity(configuration.isPressed ? 0.3 : 0.15))
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .stroke(color.opacity(0.3), lineWidth: 1)
            )
    }
}
