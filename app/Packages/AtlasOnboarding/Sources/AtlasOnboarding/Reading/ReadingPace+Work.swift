extension ReadingPace {
  /// Work the setup window shows the progress of, such as a VM's add, by what moves it on: how closely the follow
  /// readings keep up with it.
  public enum Work: Equatable, Sendable {
    /// It moves by itself, as a download or an install does: a follow reading every ``ReadingPace/minimumGap``.
    case moving
    /// It waits for the person, as for their answer or for what they allow in a VM's window: a follow reading every
    /// ``ReadingPace/waitingEvery``.
    case waiting
  }
}
