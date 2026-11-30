import AsyncSupportTesting
import AtlasCommands
import AtlasCommandsTesting
import Testing

extension ScriptedCommands {
  /// How many full readings of the setup window's facts ran: `atlas onboarding status`.
  var statusReadings: Int {
    ran.count { $0 == Action.onboardingStatus.arguments }
  }

  /// How many follow readings of a VM's add ran: `atlas desktop list`.
  var listReadings: Int {
    ran.count { $0 == Action.listDesktops.arguments }
  }

  /// How many readings of either lane ran.
  var readings: Int { statusReadings + listReadings }
}

extension ManualClock {
  /// Lets the setup window's pause between two readings pass, and waits for the reading that follows it, in whichever
  /// lane: until it has started, and, unless a test holds it under way, landed.
  ///
  /// - Parameters:
  ///   - commands: The window's commands, whose readings are counted.
  ///   - sourceLocation: Where a failure is reported: the caller's line.
  /// - Returns: How long the window paused.
  /// - Throws: The failed requirement, when the window never pauses or never reads again.
  @MainActor
  @discardableResult
  func nextReading(
    of commands: ScriptedCommands,
    sourceLocation: SourceLocation = #_sourceLocation
  ) async throws -> Duration {
    try await untilSleeping(1, "the readings never paused", sourceLocation: sourceLocation)
    let pause = try #require(waiting.min(), sourceLocation: sourceLocation)
    let before = commands.readings
    advance(by: pause)
    try await settle("nothing was read again", sourceLocation: sourceLocation) {
      commands.readings > before
    }
    // Behind the reading's own turn: a reading no test holds has answered, and what it read has landed.
    await afterQueuedWork()
    return pause
  }

  /// Lets the setup window read, pause after pause, until `total` has passed on this clock.
  ///
  /// - Parameters:
  ///   - total: How long to let pass, at least.
  ///   - commands: The window's commands.
  ///   - sourceLocation: Where a failure is reported: the caller's line.
  /// - Returns: Each pause, in order.
  /// - Throws: The failed requirement, when the window never pauses or never reads again.
  @MainActor
  @discardableResult
  func pauses(
    for total: Duration,
    of commands: ScriptedCommands,
    sourceLocation: SourceLocation = #_sourceLocation
  ) async throws -> [Duration] {
    var pauses: [Duration] = []
    var waited = Duration.zero
    while waited < total {
      let pause = try await nextReading(of: commands, sourceLocation: sourceLocation)
      pauses.append(pause)
      waited += pause
    }
    return pauses
  }
}
