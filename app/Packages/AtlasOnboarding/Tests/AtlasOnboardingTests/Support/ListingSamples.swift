import Foundation

/// A VM as `atlas desktop list` writes it, and as `atlas onboarding status` writes the one it names in `adding`: one
/// function writes both (`list_with` in `crates/client/src/vm/listing.rs`, its facts from `facts.rs`). Every field
/// the command writes is here, those the setup window does not read among them.
///
/// - Parameters:
///   - name: Its name in the settings.
///   - id: Its desktop ID.
///   - lifecycle: `adding`, `created` or `removing`.
///   - listed: Whether the settings list it yet.
///   - steps: The steps of its add done.
///   - progress: What Atlas VM says of making it, or nil while it says nothing.
///   - setup: Where its setup stands, once its window opened.
///   - allowed: What the guest says it allows in the setup window, once it opened.
///   - running: Whether its add's process runs; nil when that cannot be told.
///   - failure: Why its add stopped short, if it did.
/// - Returns: The VM's entry.
func listedVM(
  name: String = "vm-2",
  id: String = "2c3d4e5f6a7b8c9d0e1f2a3b",
  lifecycle: String = "adding",
  listed: Bool = false,
  steps: [String] = ["agent"],
  progress: [String: Any]? = nil,
  setup: String? = nil,
  allowed: [String: Any]? = nil,
  running: Bool? = true,
  failure: String? = nil
) -> [String: Any] {
  let adding = lifecycle == "adding"
  let null: Any = NSNull()
  let adder: Any = adding ? ["running": running.map { $0 as Any } ?? null] : null
  let disk: Any = adding ? null : ["used": 31_000_000_000, "size": 128_000_000_000]
  let reach: [String: Any] =
    listed ? ["reachable": !adding] : ["reachable": false, "why": "It is not in the settings yet."]
  let can: [String] = adding ? ["remove"] : ["stop", "maintain", "remove"]
  var vm: [String: Any] = [
    "name": name, "default": false, "kind": "vm", "id": id, "listed": listed, "lifecycle": lifecycle,
    "power": ["state": adding ? "stopped" : "running", "confirmed": true],
    "progress": progress.map { $0 as Any } ?? null,
    "steps": steps,
    "disk": disk,
    "macos": ["version": null, "build": null, "latest": null, "newer": null],
    "maintenance": ["state": "none"],
    "atlas": ["state": "unknown"],
    "adder": adder,
    "setup": setup.map { $0 as Any } ?? null,
    "waiting": null,
    "allowed": allowed.map { $0 as Any } ?? null,
    "can": can,
    "reach": reach,
  ]
  if let failure { vm["failure"] = failure }
  return vm
}

/// What `atlas desktop list` prints: a Second Login first when the settings list one, then `vms`.
///
/// - Parameters:
///   - vms: The VMs, as ``listedVM(name:id:lifecycle:listed:steps:progress:setup:allowed:running:failure:)`` writes
///     them.
///   - secondLogin: Whether the settings list a Second Login.
/// - Returns: The reply's bytes.
/// - Throws: When the reply cannot be written.
func listing(_ vms: [[String: Any]], secondLogin: Bool = true) throws -> Data {
  let user: [[String: Any]] = secondLogin ? [["name": "atlas", "default": true, "kind": "user"]] : []
  let reply: [String: Any] = ["ok": true, "settings": "~/.config/atlas.toml", "desktops": user + vms]
  return try JSONSerialization.data(withJSONObject: reply)
}
