/// Fill In's keys, sent into the VM one by one, each only while its window
/// may still take them: the person's press starts it, and the window
/// closing, or no longer being the setup window with the VM's view taking
/// keys, ends it before its next key.
public enum StrokeSending {
  /// Send `strokes` in order with `press`, `pause` between two; before
  /// each, end unless the task is not cancelled and `allowed` still holds.
  /// A pause that throws, as a sleep cancelled does, ends it too. Whether
  /// every key was sent.
  @MainActor
  public static func send(
    _ strokes: [KeyStroke],
    allowed: () -> Bool,
    press: (KeyStroke) -> Void,
    pause: () async throws -> Void
  ) async -> Bool {
    for (index, stroke) in strokes.enumerated() {
      if index > strokes.startIndex {
        do {
          try await pause()
        } catch {
          return false
        }
      }
      guard !Task.isCancelled, allowed() else { return false }
      press(stroke)
    }
    return true
  }
}
