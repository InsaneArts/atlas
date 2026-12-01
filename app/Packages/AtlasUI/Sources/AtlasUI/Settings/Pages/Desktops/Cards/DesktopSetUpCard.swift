import SwiftUI

/// The card of a VM not set up yet, dimmed, with Set Up… at its trailing edge, which opens the setup window to add one;
/// once a VM is set up it reads Add Another VM, so it is never taken for a second card of the VM there.
/// It is no desktop to select, so only its button takes the keyboard's focus; VoiceOver reads the card's words, then
/// the button.
struct DesktopSetUpCard: View {
  /// The card's title while no VM is set up: the kind it adds.
  static let title = "VM"
  /// How it stands then.
  static let line = "Not set up"
  /// The card's title once a VM is set up.
  static let anotherTitle = "Add Another VM"
  /// How it stands then.
  static let anotherLine = "Another VM fits on this Mac"
  /// Its button.
  static let button = "Set Up…"

  /// Whether a VM is set up already, so the card adds another.
  let addsAnother: Bool
  /// Receives what the person does.
  let send: @MainActor (SettingsEvent) -> Void
  /// Where the keyboard's focus stands among the cards, which Set Up… takes as its card's.
  let focus: FocusState<DesktopCardStop?>.Binding

  /// The dimmed card and its button.
  var body: some View {
    DesktopCardContent(isVM: true, tone: nil, title: title, line: line, isDimmed: true) {
      Button(Self.button) { send(.addDesktop) }
        .buttonStyle(.capsule(.secondary, size: .row))
        .focused(focus, equals: .setUp)
    }
    .accessibilityElement(children: .contain)
    .accessibilityLabel(Text(verbatim: "\(title), \(line)"))
  }

  /// Its title, as a VM is set up already or not.
  private var title: String { addsAnother ? Self.anotherTitle : Self.title }

  /// How it stands, as a VM is set up already or not.
  private var line: String { addsAnother ? Self.anotherLine : Self.line }
}
