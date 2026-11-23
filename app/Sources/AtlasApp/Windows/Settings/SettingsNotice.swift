import AtlasUI

/// What the last command said, on the page that ran it.
struct SettingsNotice: Equatable {
  /// The route it shows on: a page, or an account's page.
  var route: SettingsRoute
  /// The desktop on Desktops whose rows it shows under, by its ID, or under the cards once that desktop is no longer
  /// listed; nil for none, as Second Login's rows, which are the helper's, and every other page.
  var desktop: String?
  /// The line.
  var text: String
  /// How the line reads: quiet, waiting on something that runs, or a problem.
  var kind = SettingsNote.Kind.quiet
  /// Whether Check Again said it, so it shows under "Ready to Act" rather than under the page's last group.
  var fromCheck = false
}
