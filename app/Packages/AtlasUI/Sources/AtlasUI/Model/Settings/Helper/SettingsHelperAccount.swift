/// The helper as an account: its name, which the Helper menu's items name, and its status.
public struct SettingsHelperAccount: Equatable, Sendable, Identifiable {
  /// The helper as people know it, such as "Atlas".
  public var name: String
  /// The helper's status, as Second Login's card says it.
  public var status: StatusSummary

  /// Creates the account.
  ///
  /// - Parameters:
  ///   - name: The helper as people know it.
  ///   - status: The helper's status.
  public init(name: String, status: StatusSummary) {
    self.name = name
    self.status = status
  }

  /// The rows hold one account.
  public var id: String { name }
}
