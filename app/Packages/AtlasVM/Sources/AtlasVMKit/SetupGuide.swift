/// Where a new VM's setup stands, as its add last told the setup window's
/// guide from the guest's own word: whether each of its two permissions is
/// allowed, whether the guest's daemon is restarting to take Screen
/// Recording, whether Atlas is checking the guest's screen once both are
/// allowed, and whether macOS asks once more there, in an alert the person
/// answers. Nothing of the guest's keyboard: Fill In types for the U.S.
/// layout, the only one a VM Atlas just made has.
public struct SetupGuide: Equatable, Sendable {
  /// Whether Screen & System Audio Recording is allowed.
  public var recording: Bool
  /// Whether Accessibility is allowed.
  public var accessibility: Bool
  /// Whether the guest's daemon is restarting to take Screen Recording.
  public var restarting: Bool
  /// Whether macOS asks once more in the guest, whether Atlas may see its
  /// screen without asking each time: the person clicks Allow there.
  public var asking: Bool
  /// Whether both are allowed and Atlas in the guest is still checking its
  /// screen, to see whether macOS asks once more: the setup is not done
  /// until it has.
  public var checking: Bool

  /// A setup where the add said `recording` and `accessibility` are
  /// allowed or not, the guest `restarting` or not, macOS `asking` once
  /// more or not, Atlas `checking` the guest's screen or not.
  public init(
    recording: Bool,
    accessibility: Bool,
    restarting: Bool = false,
    asking: Bool = false,
    checking: Bool = false
  ) {
    self.recording = recording
    self.accessibility = accessibility
    self.restarting = restarting
    self.asking = asking
    self.checking = checking
  }

  /// Where Screen & System Audio Recording, then Accessibility, stand. While
  /// the guest restarts, the first is taken and the second is next; else the
  /// first not allowed is the one to do now.
  public var standings: [GuideStanding] {
    if restarting { return [.allowed, .next] }
    switch (recording, accessibility) {
    case (true, true): return [.allowed, .allowed]
    case (true, false): return [.allowed, .current]
    case (false, true): return [.current, .allowed]
    case (false, false): return [.current, .later]
    }
  }

  /// Whether both are allowed, Atlas has checked the guest's screen and
  /// macOS asks nothing more: the setup is done, and its window closes.
  public var isDone: Bool { !asking && !checking && standings.allSatisfy { $0 == .allowed } }

  /// Whether one of the two is to be done now, in the VM: the time macOS
  /// asks for an administrator at each switch.
  public var isAllowing: Bool { standings.contains(.current) }

  /// Whether Fill In may type now: a switch is to be turned on and macOS asks
  /// nothing else meanwhile, as keys then go to its alert or whatever lies
  /// under it, never to the prompt they are for.
  public var mayFillIn: Bool { isAllowing && !asking }
}
