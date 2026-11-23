/// The Settings window: the route it shows, its sidebar of pages, each page's state, and the alert
/// or sheet over it.
public struct SettingsState: Equatable, Sendable {
  /// The route shown.
  public var route: SettingsRoute
  /// The sidebar: its rows and the search over them.
  public var sidebar: SettingsSidebarState
  /// The values of the General and Activity pages, which one binding edits.
  public var general: SettingsGeneralState
  /// Second Login's rows on Desktops, the helper's.
  public var helper: SettingsHelperState
  /// The cards at the top of Desktops, one for each desktop.
  public var desktops: SettingsDesktopsState
  /// The rows of the VM selected on Desktops; nil while Second Login is, whose rows are the helper's.
  public var vm: SettingsVMState?
  /// The Accounts page.
  public var accounts: SettingsAccountsState
  /// The page of the account shown; nil while no account's page shows.
  public var account: SettingsAccountPageState?
  /// What the last change asked from an account's page said, whichever route shows now, so it is heard as it lands
  /// even after the person left that page; its page shows it again on return. Nil for none.
  public var accountNotice: SettingsNote?
  /// The Privacy page; nil until Atlas has looked at the person's files.
  public var privacy: SettingsFilesState?
  /// The Integrations page.
  public var agents: SettingsAgentsState
  /// The About page.
  public var about: SettingsAboutState
  /// The alert over the whole window, if one is asked.
  public var alert: AlertCardState<AlertChoice>?
  /// Sign In to a Site…'s sheet over the whole window, while it shows.
  public var signIn: SignInSheetState?

  /// Creates the window's state.
  ///
  /// - Parameters:
  ///   - route: The route shown.
  ///   - sidebar: The sidebar.
  ///   - general: The values of the General and Activity pages.
  ///   - helper: Second Login's rows.
  ///   - desktops: The cards at the top of Desktops.
  ///   - vm: The rows of the VM selected; none by default.
  ///   - accounts: The Accounts page.
  ///   - account: The page of the account shown; none by default.
  ///   - accountNotice: What the last change asked from an account's page said; none by default.
  ///   - privacy: The Privacy page; nil until Atlas has looked.
  ///   - agents: The Integrations page.
  ///   - about: The About page.
  ///   - alert: The alert over the whole window, if one is asked.
  ///   - signIn: Sign In to a Site…'s sheet, while it shows; none by default.
  public init(
    route: SettingsRoute,
    sidebar: SettingsSidebarState,
    general: SettingsGeneralState,
    helper: SettingsHelperState,
    desktops: SettingsDesktopsState,
    vm: SettingsVMState? = nil,
    accounts: SettingsAccountsState,
    account: SettingsAccountPageState? = nil,
    accountNotice: SettingsNote? = nil,
    privacy: SettingsFilesState?,
    agents: SettingsAgentsState,
    about: SettingsAboutState,
    alert: AlertCardState<AlertChoice>? = nil,
    signIn: SignInSheetState? = nil
  ) {
    self.route = route
    self.sidebar = sidebar
    self.general = general
    self.helper = helper
    self.desktops = desktops
    self.vm = vm
    self.accounts = accounts
    self.account = account
    self.accountNotice = accountNotice
    self.privacy = privacy
    self.agents = agents
    self.about = about
    self.alert = alert
    self.signIn = signIn
  }

  /// The title of the route shown, which the bar and the window's title show: its page's, or its account's name.
  public var title: String {
    switch route {
    case .page(let page): sidebar.title(of: page)
    case .account(let id):
      account.map(\.title) ?? accounts.rows?.first { $0.id == id }?.title ?? sidebar.title(of: .accounts)
    }
  }
}
