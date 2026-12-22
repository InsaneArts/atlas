/// The helper alerts' words, the same in every window that asks them: recovery, the switch, and log out and its
/// forced form, each with its title, sentence and buttons, their running words and Recover's done title.
extension HelperWords {
  /// The way out of an alert the person asked for.
  static let cancel = "Cancel"
  /// The recovery alert's title.
  static let recoverTitle = "Recover the helper?"
  /// The recovery alert's sentence while an action's outcome is unknown.
  static let recoverUnfinished =
    "An action may not have finished. Atlas checks the helper and starts its mouse and keyboard again."
  /// The recovery alert's sentence while the helper's input stopped.
  static let recoverInput = "Mouse and keyboard stopped in the helper. Atlas checks the helper and starts them again."
  /// The recovery alert's sentence when it was asked for otherwise.
  static let recoverAsked = "Atlas checks the helper and starts it again."
  /// The recovery alert's button.
  static let recover = "Recover"
  /// The recovery alert's button while recovery runs.
  static let recovering = "Recovering…"
  /// The recovery alert's title once it worked, just before it closes.
  static let recovered = "The helper is ready"
  /// The recovery alert's message once it worked, in the message's place.
  static let recoveredMessage = "Mouse and keyboard work again."
  /// The one button a done alert shows, which closes it.
  static let done = "Done"
  /// The switch alert's title.
  static let switchTitle = "Switch to the helper?"
  /// The switch alert's sentence.
  static let switchMessage =
    "The login window opens so you can log in to the helper. If only your own account shows, move the pointer over it. Everything here keeps running, and you can switch back any time."
  /// The switch alert's button.
  static let switchButton = "Switch"
  /// The switch alert's button while it runs.
  static let switching = "Switching…"
  /// The log-out alert's title.
  static let logOutTitle = "Log out the helper?"
  /// The log-out alert's sentence.
  static let logOutMessage = "Its apps quit, and agents can't use it until you log in to it again."
  /// The log-out alert's button.
  static let logOutButton = "Log Out"
  /// The log-out alert's button while it runs.
  static let loggingOut = "Logging Out…"
  /// The forced log-out alert's title, after an app held a log-out up.
  static let logOutHeldTitle = "The helper didn't log out"
  /// The forced log-out alert's sentence.
  static let logOutHeldMessage =
    "An app in the helper is holding it up. Log Out Anyway quits it, and anything unsaved there is lost."
  /// The forced log-out alert's button.
  static let logOutAnyway = "Log Out Anyway"
}
