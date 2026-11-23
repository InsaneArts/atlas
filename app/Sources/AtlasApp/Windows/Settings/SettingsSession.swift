import AtlasService
import AtlasUI

/// What the Settings window is doing: where it stands, the alert asked, what runs, and what the last
/// command said.
struct SettingsSession: Equatable {
  /// The route shown.
  var route = SettingsRoute.page(.helper)
  /// Each account as Atlas last listed it, by id, so an account's page keeps its newest name while Atlas can't read
  /// its list.
  var knownAccounts: [String: ViewerStatus.Account] = [:]
  /// The alert asked, if any.
  var alert: SettingsAlert?
  /// Whether the alert's command runs now, so its buttons wait.
  var alertRunning = false
  /// Why the alert's Recover was refused, shown in the alert until it is answered; nil for none.
  var alertRefusal: String?
  /// Whether the alert's Recover worked and the alert holds, saying Recovered, before it closes.
  var alertDone = false
  /// Whether Check Again's reading runs now.
  var checking = false
  /// Whether Atlas closes a login now, under the person's approval.
  var closing = false
  /// The desktop selected on Desktops, by its ID, while the window is open; nil for the default one.
  var selectedDesktop: String?
  /// The desktop whose command runs now, by its ID, so its page's buttons wait; nil while none runs.
  var desktopWorking: String?
  /// What the desktop's command running now waits on, in words, which its page shows with a spinner.
  var desktopWaiting: String?
  /// Whether a change to the accounts list runs now.
  var accountsWorking = false
  /// The level each account is being set to, while its change runs, which its page shows at once.
  var changingLevel: [String: AccountLevel] = [:]
  /// Where a check for updates stands.
  var update = SettingsUpdate.idle
  /// What the last command said, on the page that ran it.
  var notice: SettingsNotice?
  /// Why each agent's last Connect or Disconnect failed, by id; cleared when status confirms the requested state.
  var connectFailures: [String: SettingsAgentFailure] = [:]
}
