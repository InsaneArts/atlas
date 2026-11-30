import AsyncSupportTesting
import AtlasCommands
import Foundation

/// When each of the setup window's readings started, on a clock a test moves by hand, and in which lane: kept as the
/// window's commands start, so a test can tell the two lanes' paces apart.
final class ReadingLog {
  /// One reading: when it started, and whether it was the full one.
  typealias Reading = (at: Duration, isFull: Bool)

  /// The readings, in the order they started.
  private(set) var readings: [Reading] = []
  /// The clock the window runs on.
  private let clock: ManualClock

  /// A log on `clock`.
  ///
  /// - Parameter clock: The clock the window runs on.
  init(clock: ManualClock) {
    self.clock = clock
  }

  /// Notes a command of the window as it starts: a reading of either lane is kept, anything else is not.
  ///
  /// - Parameter arguments: The command's arguments.
  func note(_ arguments: [String]) {
    let isFull = arguments == Action.onboardingStatus.arguments
    guard isFull || arguments == Action.listDesktops.arguments else { return }
    readings.append((clock.now.offset, isFull))
  }

  /// The readings that started after `time`.
  ///
  /// - Parameter time: The time on the clock.
  /// - Returns: The later readings, in order.
  func after(_ time: Duration) -> [Reading] {
    readings.filter { $0.at > time }
  }

  /// The times between each two of `readings` in a row.
  ///
  /// - Parameter readings: Readings, in order.
  /// - Returns: The gaps, one fewer than the readings.
  static func gaps(_ readings: [Reading]) -> [Duration] {
    zip(readings, readings.dropFirst())
      .map { $1.at - $0.at }
  }
}
