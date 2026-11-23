/// Where one permission stands in a setup window's guide.
public enum GuideStanding: Equatable, Sendable {
  /// It is allowed.
  case allowed
  /// It is the one to turn on in the VM now.
  case current
  /// It comes once the guest's daemon restarted.
  case next
  /// It comes after the one to do now.
  case later
}
