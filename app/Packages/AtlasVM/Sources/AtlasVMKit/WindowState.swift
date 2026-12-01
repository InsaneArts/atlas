/// Whether a VM's window is open, and whether the person can see it, as its
/// runner sees it now: an open one, seen or not, may take the person's
/// input.
public enum WindowState: String, Codable, Equatable, Sendable {
  /// It is open, and the person can see it.
  case open
  /// It is open, but the person cannot see it: minimized, behind other
  /// windows or on another Space. It keeps its input, and is brought
  /// forward by opening it again.
  case hidden
  /// It is closed.
  case closed

  /// A window `open`, on screen or minimized, until it is closed; `seen`
  /// when the person can see it there.
  public init(open: Bool, seen: Bool) {
    if !open {
      self = .closed
    } else {
      self = seen ? .open : .hidden
    }
  }

  /// Whether it is open, seen or not: one that may take the person's input.
  public var isOpen: Bool { self != .closed }
}
