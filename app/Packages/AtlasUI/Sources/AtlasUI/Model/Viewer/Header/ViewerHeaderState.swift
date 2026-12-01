/// The header over the helper's screen: who has the helper, such as "understudy" and "Claude Code · has the helper",
/// "You" and "have control of the helper", or the helper's state alone.
public struct ViewerHeaderState: Equatable, Sendable {
  /// Who, or the helper's state, in the header's semibold.
  public var who: String
  /// What they do with it, after them in grey; empty for none.
  public var what: String
  /// How ``who`` reads: orange when the helper needs the person or agents are stopped, plain otherwise.
  public var tone: StatusTone
  /// Whether ``what`` shows: not in a narrow card, where ``who`` takes the line.
  public var showsWhat: Bool
  /// A tag at the line's trailing end, such as "Screen · Hidden from agents" while the person signs in; nil for none.
  public var tag: String?
  /// The title of the desktop shown, such as "VM", on the popup at the header's trailing end that picks the desktop
  /// shown, while more than one is set up; nil while one is.
  public var desktop: String?

  /// The words the header draws, who and what as they show, which tell one line from the next: new words swap the
  /// line, a new tone for the same words lands in place.
  var words: [String] {
    [who, showsWhat ? what : ""]
  }

  /// Creates the header's state.
  ///
  /// - Parameters:
  ///   - who: Who, or the helper's state.
  ///   - what: What they do with it; none by default.
  ///   - tone: How `who` reads; quiet by default.
  ///   - showsWhat: Whether `what` shows; yes by default.
  ///   - tag: A tag at the line's trailing end; none by default.
  ///   - desktop: The title of the desktop shown, on the popup that picks it; none by default.
  public init(
    who: String,
    what: String = "",
    tone: StatusTone = .quiet,
    showsWhat: Bool = true,
    tag: String? = nil,
    desktop: String? = nil
  ) {
    self.who = who
    self.what = what
    self.tone = tone
    self.showsWhat = showsWhat
    self.tag = tag
    self.desktop = desktop
  }
}
