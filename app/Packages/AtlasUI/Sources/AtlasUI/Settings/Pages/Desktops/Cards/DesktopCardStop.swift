/// Where the keyboard's focus stands among the desktop cards: a desktop's card, or the Set Up… of the card of a VM not
/// set up yet.
enum DesktopCardStop: Hashable, Sendable {
  /// The card of the desktop with this ID.
  case desktop(String)
  /// Set Up… on the "VM · Not set up" card.
  case setUp

  /// The desktop the stop selects; nil for Set Up…, which selects none.
  var desktop: String? {
    switch self {
    case .desktop(let id): id
    case .setUp: nil
    }
  }
}
