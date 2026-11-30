/// What `atlas` answers while a VM is added beside a Second Login, for the setup window's suites about an add: the
/// status readings of the add as it goes, the desktops listed meanwhile, in which the VM is written the same way, and
/// the add's own refusal.
enum AddReplies {
  /// The steps of an add done once Atlas in the VM is connected, before the VM's window opens.
  static let made = ["agent", "created", "started", "enrolled", "installed", "listed", "keeper", "paired", "closed"]

  /// Atlas VM installing macOS, 19% done.
  static let installing = #"{"phase": "installing", "received": null, "total": null, "fraction": 0.19}"#

  /// What `atlas desktop add vm` says once the person did not allow it.
  static let refused =
    #"{"code": "denied", "error": "The person did not allow it in Atlas.app; nothing was done.", "ok": false}"#

  /// A status reading with Second Login set up and finished, on a Mac that can make a VM, as Settings' card opens the
  /// window.
  ///
  /// - Parameter adding: The VM being added beside it, as ``adding(_:steps:setup:running:failure:)`` writes it.
  /// - Returns: The reply.
  static func setUp(adding: String? = nil) -> String {
    let added = adding.map { #", "adding": \#($0)"# } ?? ""
    return """
      {"ok": true, "role": "controller", "me": {"name": "me"}, "app": {"installed": true, "signed": true},
       "configured": true, "finished": true, "candidates": [], "desktops": {"vm": {"available": true}},
       "helper": {"exists": true, "uid": 502, "name": "atlas", "paired": true, "answering": true, "hidden": true,
                  "permissions": {"screenCapture": true, "accessibility": true}}\(added)}
      """
  }

  /// The VM `vm-2`, with the desktop ID `2c3d`, being added: as the status reply names it, and as the list of desktops
  /// shows it.
  ///
  /// - Parameters:
  ///   - progress: What Atlas VM says of making it, or nil while it says nothing.
  ///   - steps: The steps of its add done.
  ///   - setup: Where its setup stands, once its window opened.
  ///   - running: Whether its add's process runs.
  ///   - failure: Why its add stopped short, if it did.
  /// - Returns: The VM, as both replies write it.
  static func adding(
    _ progress: String? = nil,
    steps: [String] = ["agent"],
    setup: String? = nil,
    running: Bool = true,
    failure: String? = nil
  ) -> String {
    let standing = setup.map { #""\#($0)""# } ?? "null"
    let why = failure.map { #", "failure": "\#($0)""# } ?? ""
    let done = steps.map { #""\#($0)""# }
      .joined(separator: ", ")
    return """
      {"id": "2c3d", "name": "vm-2", "default": false, "kind": "vm", "listed": false, "lifecycle": "adding",
       "power": {"state": "stopped", "confirmed": true}, "progress": \(progress ?? "null"), "steps": [\(done)],
       "adder": {"running": \(running)}, "setup": \(standing), "allowed": null, "can": []\(why)}
      """
  }

  /// The VM `vm-2` once its add ended, as the list of desktops shows it.
  ///
  /// - Parameter lifecycle: Where it stands: `created` once made, or `removing`.
  /// - Returns: The VM.
  static func ended(_ lifecycle: String) -> String {
    """
    {"id": "2c3d", "name": "vm-2", "default": false, "kind": "vm", "listed": true, "lifecycle": "\(lifecycle)",
     "power": {"state": "running", "confirmed": true}, "progress": null, "steps": [], "adder": null, "setup": null,
     "allowed": null, "can": ["stop", "maintain", "remove"]}
    """
  }

  /// Another VM, `work`, made before: as the list of desktops shows it beside the one being added.
  static let madeBefore = """
    {"id": "39914d6c", "name": "work", "default": false, "kind": "vm", "listed": true, "lifecycle": "created",
     "power": {"state": "running", "confirmed": true}, "progress": null, "steps": [], "adder": null, "setup": null,
     "allowed": null, "can": ["stop", "maintain", "remove"]}
    """

  /// What `atlas desktop list` says beside Second Login.
  ///
  /// - Parameters:
  ///   - vm: The VM `vm-2` as it is listed, being added or once its add ended; nil when it is not listed.
  ///   - other: Another VM listed before it, such as ``madeBefore``; none by default.
  /// - Returns: The reply.
  static func list(_ vm: String?, beside other: String? = nil) -> String {
    let listed =
      [other, vm]
      .compactMap { $0 }
      .map { ", \($0)" }
      .joined()
    return #"{"ok": true, "settings": "~/.config/atlas.toml", "desktops": ["#
      + #"{"name": "atlas", "default": true, "kind": "user"}\#(listed)]}"#
  }
}
