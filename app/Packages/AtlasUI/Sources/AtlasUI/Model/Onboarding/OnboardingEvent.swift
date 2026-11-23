/// What the person did in the setup window.
public enum OnboardingEvent: Hashable, Sendable {
  /// Get Started on the welcome.
  case begin
  /// Back, to the screen before.
  case back
  /// A desktop picked in the choice of where agents work.
  ///
  /// - Parameter kind: The kind of desktop.
  case pickDesktop(OnboardingDesktopKind)
  /// Continue on the choice of where agents work.
  case continueDesktop
  /// Go On, once the VM's add stopped with no reason: ask it again.
  case goOnAdding
  /// Try Again, once the VM's add failed: ask it again.
  case retryAdding
  /// An account picked in the choice.
  ///
  /// - Parameter account: A new account, or the short name of one already on this Mac.
  case pick(OnboardingAccountPick)
  /// Continue on the account choice.
  case continueChoice
  /// Create Account on the form.
  case createAccount
  /// Lock and Switch, to log in to the helper.
  case lockAndSwitch
  /// Choose Another Account, while the helper asked never answered.
  case chooseAnother
  /// Close It…, to close a deleted account's login that is still open.
  case closeLeftovers
  /// Continue once it is closed: on to what the facts lead to next.
  case continueAfterClose
  /// Check Again when blocked: read the facts again.
  case checkAgain
  /// Try Again after a failed check.
  case retryFinish
  /// Continue once the check passed: on to what the facts lead to next.
  case continueFinishing
  /// An agent's switch turned on or off.
  ///
  /// - Parameters:
  ///   - id: The agent's id.
  ///   - on: Whether it is on.
  case setAgent(id: String, on: Bool)
  /// Continue on the agents screen: connect the agents.
  case connectAgents
  /// Open Atlas at login turned on or off.
  case setOpenAtLogin(Bool)
  /// Keep my home folder private from the helper, checked or not.
  case setKeepHomePrivate(Bool)
  /// Done.
  case complete
  /// Allow, in the helper.
  case allow
  /// Not Now, in the helper: the window closes and nothing is allowed.
  case notNow
  /// Show in Finder, when Atlas.app itself must move or be installed again first.
  case showInFinder
  /// Allow a permission: open its page in System Settings, with the permission panel beside it.
  ///
  /// - Parameter permission: The permission's id.
  case openSettings(id: String)
  /// Back on the permission panel: the permissions screen again.
  case closePanel
  /// Switch Back, in the helper.
  case switchBack
  /// Show the VM's Window, on the VM's permissions: Atlas VM's window, which guides them, to the front.
  case showVMWindow
}
