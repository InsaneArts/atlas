/// The VM's administrator, as the guide's card shows it for macOS's prompt: its name, and its password in the groups
/// it is read in only while the person shows it, and whether Fill In found a character it could not type.
public struct VMGuideAdmin: Equatable, Sendable {
  /// The administrator's account name in the VM.
  public var name: String
  /// The password in its groups while the person shows it; nil while it is hidden.
  public var password: [String]?
  /// Whether the last Fill In found a character it could not type, and so typed nothing.
  public var cannotFill: Bool

  /// Creates the card's administrator.
  ///
  /// - Parameters:
  ///   - name: The administrator's account name in the VM.
  ///   - password: The password in its groups while the person shows it; nil, by default, while it is hidden.
  ///   - cannotFill: Whether the last Fill In found a character it could not type; false by default.
  public init(name: String, password: [String]? = nil, cannotFill: Bool = false) {
    self.name = name
    self.password = password
    self.cannotFill = cannotFill
  }
}

extension VMGuideAdmin: CustomStringConvertible, CustomDebugStringConvertible {
  /// Never the password, so no log or message that names the card carries it.
  public var description: String { "VMGuideAdmin(\(name), shown: \(password != nil))" }

  /// As its description.
  public var debugDescription: String { description }
}
