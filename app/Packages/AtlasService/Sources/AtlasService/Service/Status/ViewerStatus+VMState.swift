extension ViewerStatus {
  /// What a VM shown is, by the service's one word, beside its mode: what the panel offers for it follows.
  public enum VMState: String, Decodable, Equatable, Sendable {
    /// The person's maintenance holds it: its window is the person's, and agents wait.
    case maintenance
    /// Atlas VM says it is stopped: it starts when an agent needs it, or with Start.
    case off
    /// Agents wait there by a Stop its guest saved itself, such as its connection to this Mac lost, or by an update
    /// of its Atlas: the person's Resume lifts it.
    case held
    /// The person's own Stop holds agents there.
    case stopped
    /// An update of its Atlas is under way: agents wait until it is done, and no Resume is offered meanwhile.
    case updating
    /// This Mac's Stop holds agents there and the VM is stopped: Start it, then Resume.
    case stoppedOff
    /// It is still being added, its setup done: the Resume that ends its add is the person's.
    case setup
    /// None of these.
    case on
  }
}
