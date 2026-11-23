import SwiftUI

/// Second Login's rows under its card on Desktops: a login Atlas can close while there is one, whether the helper is
/// ready to act with Check Again, and Switch, Recover and Log Out for when something goes wrong. While another action
/// runs, the buttons wait and a line with a spinner names it. When Check Again ends, VoiceOver hears it once.
struct HelperRows: View {
  /// What the rows show.
  let state: SettingsHelperState
  /// Receives what the person does.
  let send: @MainActor (SettingsEvent) -> Void

  /// What it draws, from its state.
  var body: some View {
    VStack(alignment: .leading, spacing: SettingsLayout.desktopsSectionGap) {
      if let row = state.closeLogin {
        GroupedSection([row], notes: row.status.map { [.status(.working, $0)] } ?? []) { row in
          ListRow(row.title, detail: row.detail, trailing: .button(row.button), size: .compact) { send(row.event) }
            .disabled(!row.canRun)
        }
      }
      VStack(alignment: .leading, spacing: SettingsLayout.titleGap) {
        HelperReadyHeader { send(.checkAgain) }
        GroupedSection(state.ready, notes: readyNotes) { row in
          HelperReadyRow(row: row, buttons: state.buttons) { send(.askRecover) }
        }
      }
      // Check Again always lasts long enough to show, so its marks need no wait before their spinners.
      .environment(\.marksSwapAtOnce, true)
      GroupedSection(HelperRecovery.allCases, title: "When Something Goes Wrong", notes: notes) { action in
        actionRow(action)
      }
    }
    .onChange(of: state.buttons.isChecking) { _, isChecking in
      if !isChecking { announceChecked() }
    }
  }

  /// Switch…, Recover… or Log Out…, each with what it does, waiting while it cannot run; Log Out… in the destructive
  /// tint.
  ///
  /// - Parameter action: The row.
  /// - Returns: The row.
  @ViewBuilder private func actionRow(_ action: HelperRecovery) -> some View {
    switch action {
    case .switchToHelper:
      ListRowBody("Switch to the helper", detail: "Shows its login on this screen", size: .compact) {
        Button("Switch…") { send(.askSwitch) }
          .buttonStyle(.capsule(.secondary, size: .row))
          .help(state.buttons.switchHelp)
      }
      .disabled(!state.buttons.canSwitch)
    case .recover:
      ListRow(
        "Recover the helper",
        detail: "Restarts its mouse and keyboard",
        trailing: .button("Recover…"),
        size: .compact
      ) { send(.askRecover) }
      .disabled(!state.buttons.canRecover)
    case .logOut:
      ListRowBody("Log out the helper", detail: "Quits its apps until you log in again", size: .compact) {
        Button("Log Out…") { send(.askLogOut) }
          .buttonStyle(.capsule(.destructive, size: .row))
      }
      .disabled(!state.buttons.canLogOut)
    }
  }

  /// The line under "Ready to Act": what Check Again found when something isn't ready.
  private var readyNotes: [GroupedSectionNote] {
    [state.readyNote?.sectionNote]
      .compactMap { $0 }
  }

  /// The lines under the last section: why the buttons wait, then what the last command said.
  private var notes: [GroupedSectionNote] {
    [state.waiting.map { GroupedSectionNote.status(.working, $0) }, state.notice?.sectionNote]
      .compactMap { $0 }
  }

  /// Tells VoiceOver once that Check Again ended, and how things stand.
  private func announceChecked() {
    let ready = state.ready.allSatisfy { $0.item.state == .ready }
    AccessibilityNotification.Announcement(ready ? "Checked. All ready." : "Checked. Not everything is ready.")
      .post()
  }
}

#if DEBUG
  #Preview("Second Login") {
    SettingsPageSample { HelperRows(state: PreviewStates.settingsHelper.helper) { _ in } }
  }

  #Preview("Second Login, a deleted account still logged in") {
    SettingsPageSample { HelperRows(state: PreviewStates.settingsHelperLeftover.helper) { _ in } }
  }

  #Preview("Second Login not ready, dark") {
    SettingsPageSample { HelperRows(state: PreviewStates.settingsHelperNotReady.helper) { _ in } }
      .environment(\.colorScheme, .dark)
  }
#endif
