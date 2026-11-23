extension StepList {
  /// One step's words and where it stands.
  struct Step: Equatable, Sendable {
    /// What to do.
    let title: String
    /// Where or how; empty for none.
    let detail: String
    /// Where the step stands.
    let state: StepState
    /// How much of a long running step is done, from 0 to 1, drawn on its detail line as a thin bar and its percentage
    /// in place of words; nil for none, and unknown while it runs as a bar with no share.
    var meter: StepMeter?
  }
}
