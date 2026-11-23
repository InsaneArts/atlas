/// Where one permission stands in the guide beside a new VM's setup window.
public enum VMGuideStanding: Equatable, Sendable {
  /// It is allowed.
  case allowed
  /// It is the one to turn on in the VM now.
  case current
  /// It comes once Atlas restarted in the VM.
  case next
  /// It comes after the one to turn on now.
  case later
}
