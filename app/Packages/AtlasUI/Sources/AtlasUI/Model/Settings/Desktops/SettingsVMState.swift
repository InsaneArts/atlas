/// A VM's rows under its card: its rows in their sections, a line while one of its commands runs, and what the last
/// one said.
public struct SettingsVMState: Equatable, Sendable {
  /// The VM's ID.
  public var id: String
  /// Its rows, in their sections, in order.
  public var sections: [SettingsVMSection]
  /// What runs now, such as "Asking in the approval window…", while its buttons wait; nil while nothing does.
  public var waiting: String?
  /// What the last command said, under the last section; nil for nothing.
  public var notice: SettingsNote?

  /// Creates the rows' state.
  ///
  /// - Parameters:
  ///   - id: The VM's ID.
  ///   - sections: Its rows, in their sections.
  ///   - waiting: What runs now; none by default.
  ///   - notice: What the last command said; none by default.
  public init(id: String, sections: [SettingsVMSection], waiting: String? = nil, notice: SettingsNote? = nil) {
    self.id = id
    self.sections = sections
    self.waiting = waiting
    self.notice = notice
  }
}
