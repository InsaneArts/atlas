import SwiftUI

/// Desktops, the first page whatever the number of desktops: a card for each desktop in two columns, the selected one
/// ringed, and the card of a VM not set up yet while another fits; then the selected desktop's rows, Second Login's
/// the helper's and a VM's its own. Selecting another card crossfades the rows in place, as a new page does, the
/// cards staying where they are; the list's first reading, which leaves Second Login's rows as they were, does not.
/// What the last change said of a desktop no longer listed shows under the cards.
struct DesktopsPage: View {
  /// The cards.
  let desktops: SettingsDesktopsState
  /// Second Login's rows.
  let helper: SettingsHelperState
  /// The rows of the VM selected; nil while Second Login is.
  let vm: SettingsVMState?
  /// Receives what the person does.
  let send: @MainActor (SettingsEvent) -> Void
  @Environment(\.motionReduced) private var reduceMotion

  /// What it draws, from its state.
  var body: some View {
    VStack(alignment: .leading, spacing: SettingsLayout.desktopsSectionGap) {
      VStack(alignment: .leading, spacing: .zero) {
        DesktopCardGrid(state: desktops, send: send)
        if let notice = desktops.notice {
          GroupedSectionNotes(notes: [notice.sectionNote])
        }
      }
      ZStack(alignment: .topLeading) {
        rows
          .id(vm?.id)
          .transition(SettingsPageStage.transition(reduceMotion: reduceMotion))
      }
    }
  }

  /// The selected desktop's rows: the VM's while one is selected, else Second Login's.
  @ViewBuilder private var rows: some View {
    if let vm {
      VMRows(state: vm, send: send)
    } else {
      HelperRows(state: helper, send: send)
    }
  }
}

#if DEBUG
  #Preview("One desktop") {
    SettingsPageSample {
      let state = PreviewStates.settingsDesktopsOne
      DesktopsPage(desktops: state.desktops, helper: state.helper, vm: state.vm) { _ in }
    }
  }

  #Preview("Two desktops, the VM selected, dark") {
    SettingsPageSample {
      let state = PreviewStates.settingsVM
      DesktopsPage(desktops: state.desktops, helper: state.helper, vm: state.vm) { _ in }
    }
    .environment(\.colorScheme, .dark)
  }
#endif
