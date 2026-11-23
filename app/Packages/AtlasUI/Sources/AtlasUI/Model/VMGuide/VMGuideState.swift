/// The guide beside the VM in a new VM's setup window: where its two permissions stand, as Atlas last told it, and
/// the administrator for macOS's prompt.
public struct VMGuideState: Equatable, Sendable {
  /// Where Screen & System Audio Recording, then Accessibility, stand; empty until Atlas tells, which draws them with
  /// no state.
  public var standings: [VMGuideStanding]
  /// The administrator for macOS's prompt, shown while a permission is turned on; nil when none is kept.
  public var admin: VMGuideAdmin?

  /// Creates the guide's state.
  ///
  /// - Parameters:
  ///   - standings: Where each permission stands, in order; empty until Atlas tells.
  ///   - admin: The administrator for macOS's prompt; nil, by default, when none is kept.
  public init(standings: [VMGuideStanding], admin: VMGuideAdmin? = nil) {
    self.standings = standings
    self.admin = admin
  }

  /// Whether a permission is to be turned on now, in the VM.
  public var isAllowing: Bool { standings.contains(.current) }

  /// Whether Atlas is restarting in the VM to use Screen Recording, Accessibility next.
  public var isRestarting: Bool { standings.contains(.next) }

  /// Whether both are allowed, and the window closes by itself.
  public var isDone: Bool { !standings.isEmpty && standings.allSatisfy { $0 == .allowed } }
}
