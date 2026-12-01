import SwiftUI

/// One desktop's card as a button that selects it, so its rows show under the cards. VoiceOver reads its name, then how
/// it stands, and says which card is selected.
struct DesktopCardButton: View {
  /// What VoiceOver says a card does.
  static let hint = "Shows its settings below"

  /// The card.
  let card: SettingsDesktopCard
  /// Whether it is the one selected.
  let isSelected: Bool
  /// Selects it.
  let select: @MainActor () -> Void

  /// The card as a button.
  var body: some View {
    Button(action: select) {
      DesktopCardContent(isVM: card.isVM, tone: card.tone, title: card.title, line: card.line)
    }
    .buttonStyle(DesktopCardStyle(isSelected: isSelected))
    .accessibilityElement(children: .ignore)
    // An element made anew keeps none of the button's own action: it is given back, so VoiceOver can select it.
    .accessibilityAction { select() }
    .accessibilityLabel(Text(card.title))
    .accessibilityValue(Text(card.line))
    .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    .accessibilityHint(Text(verbatim: Self.hint))
  }
}
