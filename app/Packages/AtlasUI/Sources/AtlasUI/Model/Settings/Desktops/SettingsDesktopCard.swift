/// One desktop's card at the top of Desktops: its kind's symbol with its dot, its title, and how it stands, such as
/// "Ready · 2560 × 1440" or "VM · Running · 1920 × 1200".
public struct SettingsDesktopCard: Equatable, Sendable, Identifiable {
  /// The desktop's ID, which selecting it names.
  public var id: String
  /// Its title, such as "Second Login" or "work".
  public var title: String
  /// How it stands, with its screen's size while it is known.
  public var line: String
  /// Its dot's tone; quiet draws it hollow.
  public var tone: StatusTone
  /// Whether it is a VM, which its symbol shows: a window, else a person.
  public var isVM: Bool

  /// Creates a card.
  ///
  /// - Parameters:
  ///   - id: The desktop's ID.
  ///   - title: Its title.
  ///   - line: How it stands.
  ///   - tone: Its dot's tone.
  ///   - isVM: Whether it is a VM.
  public init(id: String, title: String, line: String, tone: StatusTone, isVM: Bool) {
    self.id = id
    self.title = title
    self.line = line
    self.tone = tone
    self.isVM = isVM
  }
}
