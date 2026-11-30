import AppKit
import AtlasVMKit

/// Presses keys in a VM, as its own window's view takes them from the keyboard: each a key event of this window's,
/// never one posted to the system, with Shift or Command pressed around a key that needs it. Nothing it presses is
/// logged.
@MainActor
enum KeyTyper {
  /// Shift's own key, pressed and let go around a key that needs it.
  private static let shiftKey: UInt16 = 56
  /// Command's own key, pressed and let go around a key that needs it.
  private static let commandKey: UInt16 = 55

  /// Press `stroke` in `view`, the VM's own view.
  static func press(_ stroke: KeyStroke, in view: NSView) {
    var held: [(code: UInt16, flag: NSEvent.ModifierFlags)] = []
    if stroke.command { held.append((commandKey, .command)) }
    if stroke.shift { held.append((shiftKey, .shift)) }
    var flags: NSEvent.ModifierFlags = []
    for modifier in held {
      flags.insert(modifier.flag)
      send(.flagsChanged, code: modifier.code, flags: flags, into: view)
    }
    send(.keyDown, code: stroke.code, flags: flags, into: view)
    send(.keyUp, code: stroke.code, flags: flags, into: view)
    for modifier in held.reversed() {
      flags.remove(modifier.flag)
      send(.flagsChanged, code: modifier.code, flags: flags, into: view)
    }
  }

  /// One key event of `view`'s window, handed to `view` as the keyboard would.
  private static func send(_ type: NSEvent.EventType, code: UInt16, flags: NSEvent.ModifierFlags, into view: NSView) {
    guard
      let window = view.window,
      let event = NSEvent.keyEvent(
        with: type,
        location: .zero,
        modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber,
        context: nil,
        characters: "",
        charactersIgnoringModifiers: "",
        isARepeat: false,
        keyCode: code
      )
    else { return }
    switch type {
    case .keyDown: view.keyDown(with: event)
    case .keyUp: view.keyUp(with: event)
    default: view.flagsChanged(with: event)
    }
  }
}
