/// The top of Desktops: a card for each desktop, the selected one ringed, whose rows show under the cards; a dimmed
/// card with Set Up… while another VM fits on this Mac; and what the last change said of a desktop no longer listed.
public struct SettingsDesktopsState: Equatable, Sendable {
  /// Every desktop's card, in the settings' order.
  public var cards: [SettingsDesktopCard]
  /// The ID of the card selected, whose rows show under the cards.
  public var selected: String
  /// Whether the "VM · Not set up" card shows, with Set Up…: while another VM fits on this Mac.
  public var offersVM: Bool
  /// Whether a VM is set up already, so that card reads Add Another VM.
  public var addsAnotherVM: Bool
  /// What the last change said of a desktop no longer listed, such as its removal, under the cards; nil for nothing.
  public var notice: SettingsNote?

  /// Creates the cards' state.
  ///
  /// - Parameters:
  ///   - cards: Every desktop's card, in the settings' order.
  ///   - selected: The ID of the card selected.
  ///   - offersVM: Whether the "VM · Not set up" card shows; not by default.
  ///   - addsAnotherVM: Whether a VM is set up already, so that card reads Add Another VM; not by default.
  ///   - notice: What the last change said of a desktop no longer listed; none by default.
  public init(
    cards: [SettingsDesktopCard],
    selected: String,
    offersVM: Bool = false,
    addsAnotherVM: Bool = false,
    notice: SettingsNote? = nil
  ) {
    self.cards = cards
    self.selected = selected
    self.offersVM = offersVM
    self.addsAnotherVM = addsAnotherVM
    self.notice = notice
  }

  /// The card selected; nil while none of the cards is.
  public var selectedCard: SettingsDesktopCard? {
    cards.first { $0.id == selected }
  }
}
