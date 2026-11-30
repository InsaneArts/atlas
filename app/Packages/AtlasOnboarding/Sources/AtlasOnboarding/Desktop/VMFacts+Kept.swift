extension VMFacts {
  /// This VM, with how far making it got as `previous` read it when this reading does not say: Atlas VM may be too
  /// busy to answer one reading in time, which leaves the making unknown, never back at its start. Only for the same
  /// VM with its add running by both readings, so an add asked again says how far it is itself.
  ///
  /// - Parameter previous: The VM as read before, or nil for none.
  /// - Returns: This VM, how far its making got read now or carried over.
  func keepingProgress(of previous: VMFacts?) -> VMFacts {
    guard progress == nil, let previous, previous.id == id, previous.name == name else { return self }
    guard adding, adderRunning == true, previous.adding, previous.adderRunning == true else { return self }
    var kept = self
    kept.progress = previous.progress
    return kept
  }
}
