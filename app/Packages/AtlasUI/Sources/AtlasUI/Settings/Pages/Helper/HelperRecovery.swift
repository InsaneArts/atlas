/// A row of Second Login's "When Something Goes Wrong" section.
enum HelperRecovery: CaseIterable, Identifiable {
  /// Switch…, which shows the helper's login on this screen, asking first.
  case switchToHelper
  /// Recover…, which asks first.
  case recover
  /// Log Out…, which asks first.
  case logOut

  /// Each row is listed once.
  var id: Self { self }
}
