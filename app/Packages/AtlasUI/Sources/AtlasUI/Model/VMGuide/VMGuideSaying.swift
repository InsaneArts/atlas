/// What the guide says under its steps, apart from what macOS asks once more.
public enum VMGuideSaying: Equatable, Sendable {
  /// A permission is to be turned on in the VM: the footnote and the administrator's card.
  case allowing
  /// Atlas is restarting in the VM to use Screen Recording.
  case restarting
  /// Both are allowed, and Atlas is checking the VM's screen.
  case checking
  /// Both are allowed, checked, and nothing is asked: the window closes by itself.
  case done
}
