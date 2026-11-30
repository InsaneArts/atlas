import Foundation

/// This account's VMs as `atlas desktop list` reports them. Each is written exactly as `atlas onboarding status`
/// writes the VM it names in `vm` and `adding`, as one function writes both, so the list alone tells how a VM's add
/// goes on, and what became of it once it ended. Reading it starts none of the account lookups a status reading
/// does, so the setup window follows an add with it.
public struct DesktopListing: Sendable {
  /// One VM listed: its facts, and where its lifecycle stands.
  struct Listed: Sendable {
    /// Its facts, read as the status reply's are.
    let vm: VMFacts
    /// `adding`, `created` or `removing`; nil for a VM with no record.
    let lifecycle: String?
  }

  /// The VMs, in the order listed.
  let vms: [Listed]

  /// The VMs in a reply; nil when it is no list of desktops.
  ///
  /// - Parameter json: The reply as `atlas desktop list` printed it.
  public init?(json: Data) {
    let decoder = JSONDecoder()
    guard let reply = try? decoder.decode(Reply.self, from: json), let desktops = reply.desktops else { return nil }
    vms =
      desktops
      .filter { $0.kind == "vm" }
      .map { Listed(vm: VMFacts($0.vm), lifecycle: $0.vm.lifecycle) }
  }

  /// The VM being added, as the status reply's `adding` names it: the first whose lifecycle is `adding`; nil while
  /// none is.
  public var beingAdded: VMFacts? {
    vms.first { $0.lifecycle == "adding" }?
      .vm
  }
}
