/// When the setup window reads next, in two lanes that never run together. The full reading, `atlas onboarding
/// status`, starts many processes, so the window takes one when something may have changed, watches closely for a
/// moment after, and otherwise reads only now and then; what macOS reports never brings full readings closer than
/// ``minimumGap``, and the window's own ask, after one of its commands or a press, reads as soon as the reading
/// under way ends. The follow reading reads only the work the window shows the progress of (``Work``), a VM's add,
/// through a command that starts none of those processes: it alone keeps up with that work, at the work's own pace,
/// and never speeds the full reading up. Times are how long the window has been open, so the rule needs no clock.
public struct ReadingPace: Sendable {
  /// The least time between the starts of two full readings, and between two readings of work that moves by itself:
  /// 1.5 s.
  public static let minimumGap: Duration = .milliseconds(1500)
  /// How long after a change the window takes full readings at ``minimumGap``: 10 s, as what follows a change takes a
  /// moment (the Dock comes up after a login, a job restarts after a grant).
  public static let closeWatch: Duration = .seconds(10)
  /// The time between readings of work that waits for the person: 3 s. Such a wait can last many minutes, as while
  /// the person allows Atlas in a VM's window, so the window reads half as often as while the work moves by itself,
  /// and still shows what they did within a moment.
  public static let waitingEvery: Duration = .seconds(3)
  /// The time between full readings while nothing changes: 10 s.
  public static let fallbackEvery: Duration = .seconds(10)

  /// When the last full reading started; nil before the first.
  private var lastStart: Duration?
  /// Whether the window asked for a full reading since the last one started.
  private var asked = false
  /// When something last may have changed.
  private var lastChange: Duration?
  /// The work the window shows the progress of now, such as a VM's add; nil while there is none.
  private var following: Work?
  /// When that work was last read, by a follow reading or by a full one, which reads it too; nil before the first.
  private var lastFollow: Duration?
  /// Whether a follow reading was asked for since the last one started, whatever the work.
  private var followAsked = false
  /// The times asked to take a full reading at.
  private var deadlines: [Deadline: Duration] = [:]

  /// A pace that reads at once.
  public init() {}

  /// When the next full reading starts: at once for the first and once the window asked; otherwise never before
  /// ``minimumGap`` after the last, and then as soon as a change came in, at ``minimumGap`` within ``closeWatch`` of
  /// the latest change or ask, at the earliest deadline, or ``fallbackEvery`` after the last. Work the window
  /// follows never brings it closer.
  public var next: Duration {
    guard let lastStart else { return .zero }
    if asked { return lastStart }
    let earliest = lastStart + Self.minimumGap
    var due = lastStart + Self.fallbackEvery
    if let lastChange, lastStart < lastChange + Self.closeWatch { due = min(due, earliest) }
    if let soonest = deadlines.values.min() { due = min(due, soonest) }
    return max(earliest, due)
  }

  /// When the next follow reading starts: ``minimumGap`` after the work was last read while it moves by itself,
  /// ``waitingEvery`` after while it waits for the person, and as soon as the reading under way ends once one was
  /// asked for. Nil while none is to come: with no work followed and none asked for, and before the first full
  /// reading, which reads the work too.
  public var nextFollow: Duration? {
    guard let lastFollow else { return nil }
    if followAsked { return lastFollow }
    switch following {
    case .moving: return lastFollow + Self.minimumGap
    case .waiting: return lastFollow + Self.waitingEvery
    case nil: return nil
    }
  }

  /// Something may have changed at `now`, as macOS reports.
  ///
  /// - Parameter now: The time.
  public mutating func change(at now: Duration) {
    lastChange = now
  }

  /// The window asks for a full reading at `now`, after one of its commands or a press: what follows may take a
  /// moment, so the window watches closely after it too.
  ///
  /// - Parameter now: The time.
  public mutating func ask(at now: Duration) {
    asked = true
    lastChange = now
  }

  /// Says what work the window shows the progress of now, such as a VM's add: follow readings keep up with it, at
  /// ``minimumGap`` while it moves by itself and every ``waitingEvery`` while it waits for the person; with none,
  /// none come. The full reading's pace is untouched.
  ///
  /// - Parameter work: The work under way, or nil for none.
  public mutating func follow(_ work: Work?) {
    following = work
  }

  /// Asks for one follow reading as soon as the reading under way ends, whatever the work: as when a full reading no
  /// longer names what the window followed, and only a follow reading can tell what became of it.
  public mutating func askFollow() {
    followAsked = true
  }

  /// A full reading starts at `now`: it covers every change so far and every deadline passed, and reads the work the
  /// window follows too.
  ///
  /// - Parameter now: The time.
  public mutating func start(at now: Duration) {
    lastStart = now
    lastFollow = now
    asked = false
    deadlines = deadlines.filter { $0.value > now }
  }

  /// A follow reading starts at `now`: it answers one asked for.
  ///
  /// - Parameter now: The time.
  public mutating func startFollow(at now: Duration) {
    lastFollow = now
    followAsked = false
  }

  /// Asks for a full reading at `time`, for `reason`, in place of any earlier ask for it.
  ///
  /// - Parameters:
  ///   - reason: Why.
  ///   - time: When.
  public mutating func read(_ reason: Deadline, at time: Duration) {
    deadlines[reason] = time
  }

  /// Drops the ask for `reason`.
  ///
  /// - Parameter reason: Why it was asked.
  public mutating func drop(_ reason: Deadline) {
    deadlines[reason] = nil
  }
}
