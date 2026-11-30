/// One key pressed and let go in the VM: its virtual key code, with Shift
/// held or not.
public struct KeyStroke: Equatable, Hashable, Sendable {
  /// The key, by its virtual key code.
  public var code: UInt16
  /// Whether Shift is held while it is pressed.
  public var shift: Bool
  /// Whether Command is held while it is pressed.
  public var command: Bool

  /// The key `code`, with Shift held when `shift` and Command when `command`.
  public init(code: UInt16, shift: Bool = false, command: Bool = false) {
    self.code = code
    self.shift = shift
    self.command = command
  }

  /// Tab, which moves macOS's prompt from its name to its password.
  public static let tab = KeyStroke(code: 48)
  /// Command-A, which selects what a field of macOS's prompt already holds, so what is typed next replaces it.
  public static let selectAll = KeyStroke(code: 0, command: true)
  /// Return and the keypad's Enter, which would send macOS's prompt: never
  /// typed.
  public static let sending: Set<UInt16> = [36, 76]
}

extension KeyStroke: CustomStringConvertible, CustomDebugStringConvertible {
  /// No more than that it is a key, so no log of strokes says what they type.
  public var description: String { "KeyStroke" }

  /// As its description.
  public var debugDescription: String { description }
}
