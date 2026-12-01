extension ViewerStatus {
  /// What is happening in the helper, as the service sums it up.
  public struct Overview: Decodable, Equatable, Sendable {
    /// The helper's mode; unavailable when missing or unknown. The rules (Stop, Resume, Recover) follow it.
    public var mode = HelperMode.unavailable
    /// What the helper is doing, as every agent app shows it; not ready when missing. The words follow it.
    public var state = OverviewState.notReady
    /// The state in the service's words, such as "Working"; empty when it gives none.
    public var label = ""
    /// Why the helper is in its mode, in the service's words; nil before the service gives one, which the app reads as
    /// connecting.
    public var reason: String?
    /// Whether Recover fixes what keeps the helper not ready: its input stopped or lost its display.
    public var recoverable = false
    /// Whether the service says recovery can help, including its permission and session prerequisites.
    private var recoveryEligibility: Bool?
    /// The helper's short account name.
    public var account: String?
    /// The account's full name ("Atlas"), when it has one.
    public var accountName: String?
    /// The helper as people know it: its full name, else its short one.
    public var title: String? { accountName ?? account }
    /// The helper's display, in points.
    public var display: Size?
    /// Actions of unknown outcome, waiting for recovery.
    public var pending = 0
    /// Actions a live process is still carrying out, whose outcome is not known yet.
    var inFlight = 0
    /// Commands agents started with `run` that are still running, beside whoever has control: recovery waits for
    /// them to end.
    public var commands = 0
    /// Whether a command an agent started is still running.
    public var commandRuns: Bool { commands > 0 }
    /// Recent operations, newest first.
    public var activity: [Activity] = []
    /// Whether every app speaks of host sessions: two or more are live, as the service decides.
    public var sessionsShown = false
    /// The key of the host session that has the helper now, when one does; empty for Terminal.
    public var holder: String?
    /// The host sessions the service lists, in its order: needing the person, acting, waiting, idle, then ended; each
    /// in turn by when it was last seen, newest first.
    public var hostSessions: [HostSession] = []
    /// How many more sessions there are than the service lists.
    public var moreSessions = 0
    /// The background jobs agents keep running in the helper.
    public var jobs = Jobs()
    /// Whether work an agent started on a VM the service reaches may still run, as its guest says or cannot say,
    /// while the VM is otherwise not ready; false when the service does not say.
    public var workMayRun = false
    /// Whether the helper's apps can be heard, as its daemon last said; nil when it said nothing.
    public var sound: Sound?
    /// The accounts Atlas lists for the helper; nil when Atlas can't read its list, or the service didn't say.
    public var accounts: [Account]?
    /// The newest account Atlas added after the person typed a password, for its one-time note.
    public var accountNote: AccountNote?
    /// The questions Atlas asks the person now, oldest first, without what each would send.
    public var asks: [Ask] = []
    /// What the person allowed for a task.
    public var allowed: [AllowedGrant] = []
    /// The held sign-in under way, while one is; nil for none.
    public var signingIn: SigningIn?
    /// A sign-in the service was holding when it ended, until the person finishes or cancels it; nil for none.
    public var signInInterrupted: InterruptedSignIn?
    /// What the VM shown is, by the service's word; nil for Second Login, and from a service that does not say.
    public var vm: VMState?
    /// Whether the window of the VM shown, open for maintenance, shows: `open`, `hidden` or `closed`; nil while the
    /// service cannot say.
    public var vmWindow: String?

    /// How long after an agent's last action Stop Agent stays offered, in seconds: an agent between two steps still
    /// reads as working, so Stop stays where the person reaches for it.
    static let stopStaysFor: Double = 60

    /// Whether Stop Agent is offered: an agent acts, or acted within ``stopStaysFor``, or a background job an agent
    /// started may still run (running, starting, or of a record the helper cannot read), however long ago it started,
    /// or work an agent started on a VM may (``workMayRun``), though the VM is not ready. Stop also ends that work, so
    /// it stays the person's way to end it while the desktop otherwise looks idle or unavailable, and while the person
    /// holds control, which ends no job.
    public var offersStop: Bool {
      mode == .agent
        || (mode == .observing && agentActed(within: Self.stopStaysFor))
        || (jobs.mayRun && Self.jobsStop.contains(mode))
        || workMayRun
    }

    /// The modes in which background jobs that may still run keep Stop offered: wherever the helper is reached and
    /// agents are not stopped already, the person's own control included.
    static let jobsStop: Set<HelperMode> = [.observing, .agent, .recovering, .blocked, .controlling]

    /// Whether Stop Agent is offered to the person, holding control or not: while they hold it no agent acts, so only
    /// a background job that may still run keeps Stop, as control ends no job; otherwise ``offersStop``.
    ///
    /// - Parameter holdingControl: Whether the person holds control.
    /// - Returns: Whether Stop is offered.
    public func offersStop(holdingControl: Bool) -> Bool {
      holdingControl ? jobs.mayRun || workMayRun : offersStop
    }

    /// Whether Resume Agent is offered: agents are stopped, and the VM shown runs, as a Resume reaches only a running
    /// one, and no update of its Atlas is under way, which a Resume would cut short.
    public var offersResume: Bool { mode == .stopped && vm != .stoppedOff && vm != .updating }

    /// Whether an agent did something in the helper within `seconds`, so it may still be at work between steps.
    ///
    /// - Parameter seconds: How recent counts, in seconds.
    /// - Returns: Whether the newest agent row is that recent.
    func agentActed(within seconds: Double) -> Bool {
      guard let newest = activity.first(where: { $0.actor != "viewer" }) else { return false }
      return newest.ageSeconds.map { $0 < seconds } ?? false
    }

    /// Whether Recover helps now: an action's outcome is unknown, or what keeps the helper not ready is something
    /// Recover fixes. The panel's recovery card and the viewer's alert both follow it.
    public var recoveryHelps: Bool {
      !commandRuns && (recoveryEligibility ?? (mode == .recovering || (mode == .blocked && recoverable)))
    }

    /// Whether Recover restarts the helper, as the viewer service's own recovery decides: only while an action's
    /// outcome is unknown or under way; otherwise it starts the helper's input.
    public var recoveryRestarts: Bool {
      pending > 0 || inFlight > 0
    }

    /// Creates an overview of a helper not reached yet.
    public init() {}

    /// The fields of the `overview` object.
    enum CodingKeys: String, CodingKey {
      /// Each field by the name the service writes.
      case mode, state, label, reason, recoverable, recoveryHelps, account, accountName, display, pending, inFlight,
        commands, activity, sessionsShown, holder, hostSessions, moreSessions, jobs, workMayRun, sound, accounts,
        accountNote, asks, allowed, signingIn, signInInterrupted, vm, vmWindow
    }

    /// Decodes an overview, keeping the default of anything missing or of the wrong type.
    ///
    /// - Parameter decoder: The decoder reading the `overview` object.
    /// - Throws: `DecodingError` only when it is not an object.
    public init(from decoder: any Decoder) throws {
      let container = try decoder.container(keyedBy: CodingKeys.self)
      mode = (try? container.decodeIfPresent(HelperMode.self, forKey: .mode)) ?? .unavailable
      state = (try? container.decodeIfPresent(OverviewState.self, forKey: .state)) ?? .notReady
      label = (try? container.decodeIfPresent(String.self, forKey: .label)) ?? ""
      reason = try? container.decodeIfPresent(String.self, forKey: .reason)
      recoverable = (try? container.decodeIfPresent(Bool.self, forKey: .recoverable)) ?? false
      recoveryEligibility = try? container.decodeIfPresent(Bool.self, forKey: .recoveryHelps)
      account = try? container.decodeIfPresent(String.self, forKey: .account)
      accountName = try? container.decodeIfPresent(String.self, forKey: .accountName)
      display = try? container.decodeIfPresent(Size.self, forKey: .display)
      pending = max(0, (try? container.decodeIfPresent(Int.self, forKey: .pending)) ?? 0)
      inFlight = max(0, (try? container.decodeIfPresent(Int.self, forKey: .inFlight)) ?? 0)
      commands = max(0, (try? container.decodeIfPresent(Int.self, forKey: .commands)) ?? 0)
      // Each row and session decodes on its own, so one odd entry is dropped and the rest are kept.
      activity = container.lenientList(Activity.self, forKey: .activity)
      sessionsShown = (try? container.decodeIfPresent(Bool.self, forKey: .sessionsShown)) == true
      holder = try? container.decodeIfPresent(String.self, forKey: .holder)
      hostSessions = container.lenientList(HostSession.self, forKey: .hostSessions)
      moreSessions = max(0, (try? container.decodeIfPresent(Int.self, forKey: .moreSessions)) ?? 0)
      jobs = (try? container.decodeIfPresent(Jobs.self, forKey: .jobs)) ?? Jobs()
      workMayRun = (try? container.decodeIfPresent(Bool.self, forKey: .workMayRun)) == true
      sound = try? container.decodeIfPresent(Sound.self, forKey: .sound)
      // A list keeps each account that reads. One that is missing, null, not a list, or holds accounts none of which
      // read is unknown: never empty, which would say there are none.
      let listed = (try? container.nestedUnkeyedContainer(forKey: .accounts))?.count
      if let listed {
        let read = container.lenientList(Account.self, forKey: .accounts)
        accounts = read.isEmpty && listed != 0 ? nil : read
      }
      accountNote = try? container.decodeIfPresent(AccountNote.self, forKey: .accountNote)
      asks = container.lenientList(Ask.self, forKey: .asks)
      allowed = container.lenientList(AllowedGrant.self, forKey: .allowed)
      signingIn = try? container.decodeIfPresent(SigningIn.self, forKey: .signingIn)
      signInInterrupted = try? container.decodeIfPresent(InterruptedSignIn.self, forKey: .signInInterrupted)
      vm = try? container.decodeIfPresent(VMState.self, forKey: .vm)
      vmWindow = try? container.decodeIfPresent(String.self, forKey: .vmWindow)
    }
  }
}
