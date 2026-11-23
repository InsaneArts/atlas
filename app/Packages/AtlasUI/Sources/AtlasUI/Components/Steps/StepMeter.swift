/// How much of a long running step is done, as its detail line shows it: a thin bar and its percentage.
struct StepMeter: Equatable, Sendable {
  /// How much is done, from 0 to 1; nil while it is not known, which draws the track alone and no percentage.
  let fraction: Double?

  /// The percentage under the bar, such as "77%", rounded down so it reads 100% only once done; nil while the share
  /// is not known.
  var percentage: String? {
    guard let fraction, fraction.isFinite else { return nil }
    let share = Int((min(max(fraction, 0), 1) * 100).rounded(.down))
    return "\(share)%"
  }
}
