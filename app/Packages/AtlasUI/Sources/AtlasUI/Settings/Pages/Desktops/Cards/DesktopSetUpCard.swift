import SwiftUI

/// The card of a VM not set up yet, dimmed, with Set Up… at its trailing edge, which opens the setup window to add one.
/// It is no desktop to select, so only its button takes the keyboard's focus; VoiceOver reads the card's words, then
/// the button.
struct DesktopSetUpCard: View {
  /// The card's title: the kind it adds.
  static let title = "VM"
  /// How it stands.
  static let line = "Not set up"
  /// Its button.
  static let button = "Set Up…"

  /// Receives what the person does.
  let send: @MainActor (SettingsEvent) -> Void
  /// Where the keyboard's focus stands among the cards, which Set Up… takes as its card's.
  let focus: FocusState<DesktopCardStop?>.Binding

  /// The dimmed card and its button.
  var body: some View {
    DesktopCardContent(isVM: true, tone: nil, title: Self.title, line: Self.line, isDimmed: true) {
      Button(Self.button) { send(.addDesktop) }
        .buttonStyle(.capsule(.secondary, size: .row))
        .focused(focus, equals: .setUp)
    }
    .accessibilityElement(children: .contain)
    .accessibilityLabel(Text(verbatim: "\(Self.title), \(Self.line)"))
  }
}
