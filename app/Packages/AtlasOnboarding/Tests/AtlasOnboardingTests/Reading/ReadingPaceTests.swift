import Testing

@testable import AtlasOnboarding

@Suite("ReadingPace")
struct ReadingPaceTests {
  /// A pace whose first reading started at `start`, with no change since.
  private func started(at start: Duration = .zero) -> ReadingPace {
    var pace = ReadingPace()
    pace.start(at: start)
    return pace
  }

  @Test("a change reads at once, but never sooner than the gap after the last reading")
  func changeWaitsForTheGap() {
    var pace = started()
    pace.change(at: .milliseconds(200))
    #expect(pace.next == ReadingPace.minimumGap)
    pace.start(at: .seconds(5))
    pace.change(at: .seconds(14))
    // Past the close watch, a change still reads as soon as the gap allows.
    #expect(pace.next == .milliseconds(6500))
  }

  @Test("after a change the window reads at the gap for the close watch, then falls back")
  func closeWatch() {
    var pace = started()
    pace.change(at: .seconds(1))
    var starts: [Duration] = []
    for _ in 0..<12 {
      let next = pace.next
      starts.append(next)
      pace.start(at: next)
    }
    let watched = starts.filter { $0 < .seconds(11) }
    #expect(zip(watched, watched.dropFirst()).allSatisfy { $1 - $0 == ReadingPace.minimumGap })
    let after = starts.filter { $0 >= .seconds(11) }
    #expect(zip(after, after.dropFirst()).allSatisfy { $1 - $0 == ReadingPace.fallbackEvery })
    #expect(!after.isEmpty)
  }

  @Test("a deadline brings a reading forward, but never before the gap")
  func deadline() {
    var pace = started()
    pace.read(.agentsRetry, at: .seconds(4))
    #expect(pace.next == .seconds(4))
    pace.read(.settled, at: .milliseconds(100))
    #expect(pace.next == ReadingPace.minimumGap)
    pace.drop(.settled)
    #expect(pace.next == .seconds(4))
  }

  @Test("a deadline a reading has passed is dropped, and a later one stays")
  func passedDeadline() {
    var pace = started()
    pace.read(.agentsRetry, at: .seconds(4))
    pace.read(.restartGrace, at: .seconds(30))
    pace.start(at: .seconds(4))
    #expect(pace.next == .seconds(14))
    pace.start(at: .seconds(14))
    #expect(pace.next == .seconds(24))
    pace.start(at: .seconds(24))
    #expect(pace.next == .seconds(30))
  }

  @Test("asking again for a deadline moves it")
  func movedDeadline() {
    var pace = started()
    pace.read(.restartGrace, at: .seconds(3))
    pace.read(.restartGrace, at: .seconds(8))
    #expect(pace.next == .seconds(8))
  }

  @Test("the window's own ask reads as soon as the reading under way ends, and starts the close watch")
  func ask() {
    var pace = started()
    pace.ask(at: .milliseconds(300))
    #expect(pace.next == .zero, "at once")
    pace.start(at: .milliseconds(400))
    #expect(pace.next == .milliseconds(1900), "then at the gap, for the close watch")
  }

  /// The starts of a minute of full readings at the fallback pace, after a first one at zero.
  private static let everyTenSeconds: [Duration] = [10, 20, 30, 40, 50, 60].map { .seconds($0) }

  /// The readings the window takes until `end`, each started as soon as the pace allows, the full one first when
  /// both lanes are due: when each started, and whether it was a full reading.
  private func readings(of pace: inout ReadingPace, until end: Duration) -> [(start: Duration, isFull: Bool)] {
    var readings: [(start: Duration, isFull: Bool)] = []
    while true {
      let full = pace.next
      let follow = pace.nextFollow
      let start = min(full, follow ?? full)
      guard start <= end else { return readings }
      if full <= start {
        pace.start(at: start)
        readings.append((start, true))
      } else {
        pace.startFollow(at: start)
        readings.append((start, false))
      }
    }
  }

  @Test("with no work followed there are no follow readings, and full ones come as they always did")
  func noWorkNoFollowReadings() {
    var pace = started()
    #expect(pace.nextFollow == nil)
    let taken = readings(of: &pace, until: .seconds(60))
    #expect(taken.allSatisfy { $0.isFull })
    #expect(taken.map(\.start) == Self.everyTenSeconds)
    #expect(ReadingPace().nextFollow == nil, "none before the first full reading either")
  }

  @Test("work that moves by itself is read every gap by follow readings, and full ones keep their fallback pace")
  func movingWorkIsFollowedAtTheGap() {
    var pace = started()
    pace.follow(.moving)
    let taken = readings(of: &pace, until: .seconds(60))
    let full = taken.filter { $0.isFull }
    let follow = taken.filter { !$0.isFull }
    #expect(full.map(\.start) == Self.everyTenSeconds, "the add never speeds the full reading up")
    #expect(follow.count == 36, "six between two full readings, which read the work too")
    #expect(zip(taken, taken.dropFirst()).allSatisfy { $1.start - $0.start <= ReadingPace.minimumGap })
    #expect(follow.first?.start == ReadingPace.minimumGap)
  }

  @Test("work that waits for the person is read every three seconds by follow readings, half as often")
  func waitingWorkIsFollowedEveryThreeSeconds() {
    var pace = started()
    pace.follow(.waiting)
    #expect(ReadingPace.waitingEvery == .seconds(3))
    let taken = readings(of: &pace, until: .seconds(1200))
    let follow = taken.filter { !$0.isFull }
    #expect(taken.filter { $0.isFull }.count == 120, "twenty minutes of full readings at the fallback, as with no add")
    #expect(follow.count == 360, "three between two full readings")
    #expect(follow.prefix(3).map(\.start) == [.seconds(3), .seconds(6), .seconds(9)])
  }

  @Test("once the work has ended no follow reading comes, and the full pace is what it was all along")
  func endedWorkIsFollowedNoMore() {
    var pace = started()
    pace.follow(.moving)
    _ = readings(of: &pace, until: .seconds(30))
    pace.follow(nil)
    #expect(pace.nextFollow == nil)
    let after = readings(of: &pace, until: .seconds(60))
    #expect(after.allSatisfy { $0.isFull })
    #expect(after.map(\.start) == [.seconds(40), .seconds(50), .seconds(60)])
  }

  @Test("the pace follows the work as it changes: moving, then waiting, then none, each at once")
  func thePaceFollowsTheWork() {
    var pace = started()
    pace.follow(.moving)
    pace.start(at: .seconds(30))
    #expect(pace.nextFollow == .seconds(30) + ReadingPace.minimumGap)
    pace.startFollow(at: .milliseconds(31_500))
    pace.follow(.waiting)
    #expect(pace.nextFollow == .milliseconds(31_500) + ReadingPace.waitingEvery)
    pace.follow(nil)
    #expect(pace.nextFollow == nil)
    #expect(pace.next == .seconds(30) + ReadingPace.fallbackEvery, "the full reading never moved")
  }

  @Test("a change or the window's own ask still brings full readings close, and then no follow reading is due")
  func theCloseWatchIsTheFullReadings() {
    var pace = started()
    pace.follow(.waiting)
    pace.start(at: .seconds(60))
    pace.change(at: .seconds(61))
    let watched = readings(of: &pace, until: .seconds(70))
    #expect(watched.allSatisfy { $0.isFull }, "a full reading reads the work too")
    #expect(watched.first?.start == .seconds(60) + ReadingPace.minimumGap)
    #expect(zip(watched, watched.dropFirst()).allSatisfy { $1.start - $0.start == ReadingPace.minimumGap })
    pace.ask(at: .seconds(100))
    #expect(pace.next <= .seconds(100), "at once")
  }

  @Test("a follow reading asked for comes as soon as the reading under way ends, once, whatever the work")
  func anAskedFollowReadingComesAtOnce() {
    var pace = started()
    pace.start(at: .seconds(20))
    #expect(pace.nextFollow == nil)
    pace.askFollow()
    #expect(pace.nextFollow == .seconds(20), "at once")
    #expect(pace.next == .seconds(30), "and the full reading waits its turn")
    pace.startFollow(at: .seconds(20))
    #expect(pace.nextFollow == nil, "once")
    pace.askFollow()
    pace.start(at: .seconds(30))
    #expect(pace.nextFollow == .seconds(30), "a full reading does not answer it")
  }
}
