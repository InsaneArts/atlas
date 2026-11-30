/// The guide beside the VM in a new VM's setup window: where its two permissions stand, as Atlas last told it, the
/// administrator for macOS's prompt, whether Atlas is checking the VM's screen once both are allowed, and whether
/// macOS asks once more in the VM.
public struct VMGuideState: Equatable, Sendable {
  /// Where Screen & System Audio Recording, then Accessibility, stand; empty until Atlas tells, which draws them with
  /// no state.
  public var standings: [VMGuideStanding]
  /// The administrator for macOS's prompt, shown while a permission is turned on; nil when none is kept.
  public var admin: VMGuideAdmin?
  /// Whether macOS asks once more in the VM, whether Atlas may see its screen without asking each time: the person
  /// clicks Allow there.
  public var asking: Bool
  /// Whether both are allowed and Atlas is still checking the VM's screen, to see whether macOS asks once more: the
  /// setup is not done until it has.
  public var checking: Bool

  /// Creates the guide's state.
  ///
  /// - Parameters:
  ///   - standings: Where each permission stands, in order; empty until Atlas tells.
  ///   - admin: The administrator for macOS's prompt; nil, by default, when none is kept.
  ///   - asking: Whether macOS asks once more in the VM; not, by default.
  ///   - checking: Whether Atlas is still checking the VM's screen; not, by default.
  public init(
    standings: [VMGuideStanding],
    admin: VMGuideAdmin? = nil,
    asking: Bool = false,
    checking: Bool = false
  ) {
    self.standings = standings
    self.admin = admin
    self.asking = asking
    self.checking = checking
  }

  /// Whether a permission is to be turned on now, in the VM.
  public var isAllowing: Bool { standings.contains(.current) }

  /// Whether Atlas is restarting in the VM to use Screen Recording, Accessibility next.
  public var isRestarting: Bool { standings.contains(.next) }

  /// Whether macOS asks once more in the VM, which the guide says under the steps.
  public var isAsking: Bool { asking }

  /// The administrator's card to draw: none while macOS asks once more, as keys then go to its alert or whatever lies
  /// under it, never to the prompt the card is for. It comes back once the person answered.
  public var card: VMGuideAdmin? { asking ? nil : admin }

  /// Whether both are allowed and Atlas is still checking the VM's screen, with nothing asked yet: the guide says so,
  /// and never that the window closes.
  public var isChecking: Bool { checking && !asking && isAllowed }

  /// Whether both are allowed, Atlas has checked the VM's screen and macOS asks nothing more, and the window closes by
  /// itself.
  public var isDone: Bool { !asking && !checking && isAllowed }

  /// What the guide says under its steps, apart from what macOS asks once more; nil before Atlas tells, and while
  /// both are allowed and macOS asks, which is said alone.
  public var saying: VMGuideSaying? {
    if isAllowing { return .allowing }
    if isRestarting { return .restarting }
    if isChecking { return .checking }
    return isDone ? .done : nil
  }

  /// Whether both permissions are allowed.
  private var isAllowed: Bool { !standings.isEmpty && standings.allSatisfy { $0 == .allowed } }
}
