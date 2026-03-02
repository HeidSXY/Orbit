import SwiftUI

/// Settings panel — presented as a sheet
struct SettingsView: View {
    @Environment(AppViewModel.self) var vm

    var body: some View {
        NavigationStack {
            List {
                Section("Connection") {
                    row("Workspace", vm.projectName)
                    if let server = vm.server {
                        row("Server", server.url)
                    }
                    row("WebSocket", vm.ws.isConnected ? "Connected ✓" : "Disconnected")
                }

                Section("Actions") {
                    Button("Switch Workspace") {
                        vm.switchWorkspace()
                    }
                    .foregroundStyle(Color.accentPurple)

                    Button("Disconnect") {
                        vm.showSettings = false
                        vm.disconnectAndReset()
                    }
                    .foregroundStyle(Color.error)
                }

                Section("System") {
                    row("Version", "v0.1.0")
                }
            }
            .scrollContentBackground(.hidden)
            .background(LinearGradient.orbitBackground)
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { vm.showSettings = false }
                        .foregroundStyle(Color.accentPurple)
                }
            }
        }
    }

    private func row(_ label: String, _ value: String) -> some View {
        HStack {
            Text(label)
                .foregroundStyle(Color.textSecondary)
            Spacer()
            Text(value)
                .foregroundStyle(Color.textPrimary)
                .font(.system(size: 13))
                .lineLimit(1)
        }
    }
}
