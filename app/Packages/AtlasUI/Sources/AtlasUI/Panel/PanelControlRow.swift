import SwiftUI

/// The panel's buttons, the actions on the agent: Stop while an agent works, or Resume once the person stopped agents,
/// or else the state's second action, such as End Maintenance, in a secondary slot that grows in and out as the main
/// action makes room, then the main action filling the row, in
/// the text's colour, or in the accent for Give Back as the main window's is.
/// Each names its menu item and shortcut in its tooltip, as the main window's buttons do.
struct PanelControlRow: View {
  /// The buttons' states.
  let controls: PanelControls
  /// Receives what the person does.
  let send: @MainActor (PanelEvent) -> Void

  /// Stop or Resume in its slot, then the main action filling the row.
  var body: some View {
    HStack(spacing: Spacing.s) {
      LineSwap(secondaryTitle) { shown, isDrawn, isReady in
        Button {
          if isReady && secondaryIsEnabled { send(secondaryEvent) }
        } label: {
          // Reserve Resume's width, so Stop and Resume trading places never resize either button; a wider second
          // action, such as End Maintenance, takes its own.
          ZStack {
            Text(verbatim: "Resume")
              .hidden()
            Text(shown)
              .opacity(isDrawn ? 1 : 0)
          }
        }
        .buttonStyle(.capsule(.secondary, size: .small))
        .disabled(!secondaryIsEnabled || !isReady)
        .help(secondaryHelp)
        .accessibilityLabel(shown)
        .layoutFrame("panel agent action")
        .actionSlot(showsSecondary)
      }
      LineSwap(controls.main.title) { shown, isDrawn, isReady in
        Button {
          if isReady && controls.main.isEnabled { send(controls.main.event) }
        } label: {
          Text(shown)
            .opacity(isDrawn ? 1 : 0)
        }
        .buttonStyle(.capsule(controls.main.isAccent ? .accent : .primary, size: .small, fill: true))
        .disabled(!controls.main.isEnabled || !isReady)
        .help(controls.main.help)
        .accessibilityLabel(shown)
        .layoutFrame("panel main action")
      }
    }
    .animatesActionSlots(showsSecondary)
  }

  /// Whether the secondary slot shows a button: Stop or Resume, or else the state's second action.
  private var showsSecondary: Bool {
    controls.agent != nil || controls.secondary != nil
  }

  /// The state's second action, while no Stop or Resume takes its slot.
  private var second: PanelMainButton? {
    controls.agent == nil ? controls.secondary : nil
  }

  /// The secondary button's word: Resume once agents are stopped, Stop while an agent works, else the second action's.
  private var secondaryTitle: String {
    second?.title ?? (isResume ? "Resume" : "Stop")
  }

  /// What the secondary button sends.
  private var secondaryEvent: PanelEvent {
    second?.event ?? (isResume ? .resumeAgent : .stopAgent)
  }

  /// The secondary button's tooltip.
  private var secondaryHelp: String {
    second?.help ?? controls.agentHelp
  }

  /// Whether the secondary button can be pressed: Stop always, Resume once nothing else is asked of the service, the
  /// second action as it says.
  private var secondaryIsEnabled: Bool {
    if let second { return second.isEnabled }
    guard controls.agent != nil else { return false }
    guard case .resume(let isEnabled) = controls.agent else { return true }
    return isEnabled
  }

  /// Whether the secondary button is Resume.
  private var isResume: Bool {
    guard case .resume = controls.agent else { return false }
    return true
  }
}

#if DEBUG
  #Preview("Working") {
    PanelControlRow(controls: PreviewStates.panelWorking.controls) { _ in }
      .frame(width: PanelLayout.picture.width)
      .sampleSurface()
  }

  #Preview("Stopped") {
    PanelControlRow(controls: PreviewStates.panelStopped.controls) { _ in }
      .frame(width: PanelLayout.picture.width)
      .sampleSurface()
  }

  #Preview("Interactive") {
    @Previewable @State var state = PreviewStates.panelWorking
    InteractivePreview {
      Menu(String("State")) {
        ForEach(PreviewStates.panel) { preview in
          Button(preview.name) { state = preview.value }
        }
      }
      .fixedSize()
    } content: {
      PanelControlRow(controls: state.controls) { event in
        state = PreviewStates.panel(state, applying: event)
      }
      .frame(width: PanelLayout.picture.width)
    }
  }
#endif
