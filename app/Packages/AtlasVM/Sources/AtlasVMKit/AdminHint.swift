/// A new VM's second administrator, as its setup window's guide holds it
/// while the window takes the person's input: the name and the password
/// macOS asks for at each switch in the VM, read only from the Keychain
/// item the VM's creation kept. The password is shown only once the person
/// shows it, and typed into the VM only when they press Fill In; it is
/// never said anywhere else.
public struct AdminHint: Equatable, Sendable {
  /// The administrator's account name in the guest.
  public static let name = "atlas-admin"

  private let password: String
  /// Whether the person shows the password now.
  public private(set) var revealed = false

  /// The administrator of a window opened for a new VM's setup, `setup`,
  /// whose password is `password`, as the VM's creation kept it; none for
  /// any other window, or with no password kept.
  public init?(setup: Bool, password: String?) {
    guard setup, let password, !password.isEmpty else { return nil }
    self.password = password
  }

  /// The password in the groups it is shown in, while the person shows it;
  /// none while it is hidden.
  public var shown: [String]? {
    revealed ? AdminPassphrase.grouped(password) : nil
  }

  /// Show the password, or hide it again.
  public mutating func toggle() {
    revealed.toggle()
  }

  /// The keys that type the name, Tab, then the password into the VM, by
  /// the U.S. layout's key codes, the only layout a VM Atlas just made has,
  /// and never Return: none when a character has no key there, so nothing
  /// is typed in part. Nothing the guest says chooses the keys.
  public var strokes: [KeyStroke]? {
    AdminTyping.strokes(name: Self.name, password: password, on: .us)
  }
}

extension AdminHint: CustomStringConvertible, CustomDebugStringConvertible {
  /// Never the password, so no log or message that names a hint carries it.
  public var description: String { "AdminHint(\(Self.name), revealed: \(revealed))" }

  /// As its description.
  public var debugDescription: String { description }
}
