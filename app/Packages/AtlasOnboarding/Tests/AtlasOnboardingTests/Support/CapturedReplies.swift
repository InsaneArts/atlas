import Foundation
import Testing

@testable import AtlasOnboarding

/// What `atlas --json desktop list` printed for the VM `vm-2` at points of its add, and what `atlas --json onboarding
/// status` named as `adding` at the same points: the commands' own output, taken in a home that held only that VM's
/// record and where no Atlas VM answered, hence the unknown power and no progress. Only the settings' path is written
/// here as it is on a person's Mac.
enum CapturedReplies {
  /// The list beside a Second Login, before the VM is in the settings.
  static let listBeforeListed = #"""
    {"desktops":[{"default":true,"kind":"user","name":"main"},{"adder":{"running":true},"allowed":null,
    "atlas":{"state":"unknown"},"can":["remove"],"default":false,"disk":null,"id":"2c3d4e5f6a7b8c9d0e1f2a3b",
    "kind":"vm","lifecycle":"adding","listed":false,"macos":{"build":null,"latest":null,"newer":null,
    "version":null},"maintenance":{"state":"none"},"name":"vm-2","power":{"state":"unknown",
    "why":"The VM's runner did not answer."},"progress":null,"reach":{"reachable":false,
    "why":"It is not in the settings yet."},"setup":null,"steps":["agent"],"waiting":null}],"ok":true,
    "settings":"~/.config/atlas.toml"}
    """#

  /// What the status named as `adding` at that moment.
  static let addingBeforeListed = #"""
    {"adder":{"running":true},"allowed":null,"atlas":{"state":"unknown"},"can":["remove"],"default":false,
    "disk":null,"id":"2c3d4e5f6a7b8c9d0e1f2a3b","kind":"vm","lifecycle":"adding","listed":false,
    "macos":{"build":null,"latest":null,"newer":null,"version":null},"maintenance":{"state":"none"},
    "name":"vm-2","power":{"state":"unknown","why":"The VM's runner did not answer."},"progress":null,
    "reach":{"reachable":false,"why":"It is not in the settings yet."},"ready":false,"setup":null,
    "steps":["agent"],"waiting":null}
    """#

  /// The list beside a Second Login, the VM in the settings and its window open, one permission allowed.
  static let listAtAllow = #"""
    {"desktops":[{"default":true,"kind":"user","name":"main"},{"adder":{"running":true},
    "allowed":{"accessibility":false,"asking":true,"checking":false,"screenCapture":true},
    "atlas":{"state":"unknown"},"can":["remove"],"default":false,"disk":null,"id":"2c3d4e5f6a7b8c9d0e1f2a3b",
    "kind":"vm","lifecycle":"adding","listed":true,"macos":{"build":null,"latest":null,"newer":null,
    "version":null},"maintenance":{"state":"none"},"name":"vm-2","power":{"state":"unknown",
    "why":"The VM's runner did not answer."},"progress":null,"reach":{"reachable":false,
    "why":"vm-2 is still being added."},"setup":"waiting","steps":["agent","created","started","enrolled",
    "installed","listed","keeper","paired","closed","shown"],
    "waiting":"Allow Accessibility for Atlas in System Settings."}],"ok":true,"settings":"~/.config/atlas.toml"}
    """#

  /// What the status named as `adding` at that moment.
  static let addingAtAllow = #"""
    {"adder":{"running":true},"allowed":{"accessibility":false,"asking":true,"checking":false,
    "screenCapture":true},"atlas":{"state":"unknown"},"can":["remove"],"default":false,"disk":null,
    "id":"2c3d4e5f6a7b8c9d0e1f2a3b","kind":"vm","lifecycle":"adding","listed":true,"macos":{"build":null,
    "latest":null,"newer":null,"version":null},"maintenance":{"state":"none"},"name":"vm-2",
    "power":{"state":"unknown","why":"The VM's runner did not answer."},"progress":null,
    "reach":{"reachable":false,"why":"vm-2 is still being added."},"ready":false,"setup":"waiting",
    "steps":["agent","created","started","enrolled","installed","listed","keeper","paired","closed","shown"],
    "waiting":"Allow Accessibility for Atlas in System Settings."}
    """#

  /// The list beside a Second Login, the VM set up and its add about to end.
  static let listSetUp = #"""
    {"desktops":[{"default":true,"kind":"user","name":"main"},{"adder":{"running":true},
    "allowed":{"accessibility":true,"asking":false,"checking":false,"screenCapture":true},
    "atlas":{"state":"unknown"},"can":["remove"],"default":false,"disk":null,"id":"2c3d4e5f6a7b8c9d0e1f2a3b",
    "kind":"vm","lifecycle":"adding","listed":true,"macos":{"build":null,"latest":null,"newer":null,
    "version":null},"maintenance":{"state":"none"},"name":"vm-2","power":{"state":"unknown",
    "why":"The VM's runner did not answer."},"progress":null,"reach":{"reachable":false,
    "why":"vm-2 is still being added."},"setup":"done","steps":["agent","created","started","enrolled",
    "installed","listed","keeper","paired","closed","shown","allowed","hidden","ready"],"waiting":null}],
    "ok":true,"settings":"~/.config/atlas.toml"}
    """#

  /// What the status named as `adding` at that moment.
  static let addingSetUp = #"""
    {"adder":{"running":true},"allowed":{"accessibility":true,"asking":false,"checking":false,
    "screenCapture":true},"atlas":{"state":"unknown"},"can":["remove"],"default":false,"disk":null,
    "id":"2c3d4e5f6a7b8c9d0e1f2a3b","kind":"vm","lifecycle":"adding","listed":true,"macos":{"build":null,
    "latest":null,"newer":null,"version":null},"maintenance":{"state":"none"},"name":"vm-2",
    "power":{"state":"unknown","why":"The VM's runner did not answer."},"progress":null,
    "reach":{"reachable":false,"why":"vm-2 is still being added."},"ready":false,"setup":"done","steps":["agent",
    "created","started","enrolled","installed","listed","keeper","paired","closed","shown","allowed","hidden",
    "ready"],"waiting":null}
    """#

  /// The list beside a Second Login, the add stopped short and its process gone.
  static let listStopped = #"""
    {"desktops":[{"default":true,"kind":"user","name":"main"},{"adder":{"running":false},"allowed":null,
    "atlas":{"state":"unknown"},"can":["remove"],"default":false,"disk":null,
    "failure":"The VM could not be made: its disk could not be written.","id":"2c3d4e5f6a7b8c9d0e1f2a3b",
    "kind":"vm","lifecycle":"adding","listed":false,"macos":{"build":null,"latest":null,"newer":null,
    "version":null},"maintenance":{"state":"none"},"name":"vm-2","power":{"state":"unknown",
    "why":"The VM's runner did not answer."},"progress":null,"reach":{"reachable":false,
    "why":"It is not in the settings yet."},"setup":null,"steps":["agent"],"waiting":null}],"ok":true,
    "settings":"~/.config/atlas.toml"}
    """#

  /// What the status named as `adding` at that moment.
  static let addingStopped = #"""
    {"adder":{"running":false},"allowed":null,"atlas":{"state":"unknown"},"can":["remove"],"default":false,
    "disk":null,"failure":"The VM could not be made: its disk could not be written.",
    "id":"2c3d4e5f6a7b8c9d0e1f2a3b","kind":"vm","lifecycle":"adding","listed":false,"macos":{"build":null,
    "latest":null,"newer":null,"version":null},"maintenance":{"state":"none"},"name":"vm-2",
    "power":{"state":"unknown","why":"The VM's runner did not answer."},"progress":null,
    "reach":{"reachable":false,"why":"It is not in the settings yet."},"ready":false,"setup":null,
    "steps":["agent"],"waiting":null}
    """#

  /// The list with no settings yet, as on a first setup, before the VM is in them.
  static let listAloneBeforeListed = #"""
    {"desktops":[{"adder":{"running":true},"allowed":null,"atlas":{"state":"unknown"},"can":["remove"],
    "default":false,"disk":null,"id":"2c3d4e5f6a7b8c9d0e1f2a3b","kind":"vm","lifecycle":"adding","listed":false,
    "macos":{"build":null,"latest":null,"newer":null,"version":null},"maintenance":{"state":"none"},
    "name":"vm-2","power":{"state":"unknown","why":"The VM's runner did not answer."},"progress":null,
    "reach":{"reachable":false,"why":"It is not in the settings yet."},"setup":null,"steps":["agent","created",
    "started"],"waiting":null}],"ok":true,"settings":"~/.config/atlas.toml"}
    """#

  /// The list with the VM alone in the settings, still being added.
  static let listAloneListed = #"""
    {"desktops":[{"adder":{"running":true},"allowed":null,"atlas":{"state":"unknown"},"can":["remove"],
    "default":true,"disk":null,"id":"2c3d4e5f6a7b8c9d0e1f2a3b","kind":"vm","lifecycle":"adding","listed":true,
    "macos":{"build":null,"latest":null,"newer":null,"version":null},"maintenance":{"state":"none"},
    "name":"vm-2","power":{"state":"unknown","why":"The VM's runner did not answer."},"progress":null,
    "reach":{"reachable":false,"why":"vm-2 is still being added."},"setup":null,"steps":["agent","created",
    "started","enrolled","installed","listed","keeper","paired","closed"],"waiting":null}],"ok":true,
    "settings":"~/.config/atlas.toml"}
    """#

  /// The list beside a Second Login once the VM is made.
  static let listMade = #"""
    {"desktops":[{"default":true,"kind":"user","name":"main"},{"adder":null,"allowed":null,
    "atlas":{"state":"unknown"},"can":["maintain","remove"],"default":false,"disk":null,
    "id":"2c3d4e5f6a7b8c9d0e1f2a3b","kind":"vm","lifecycle":"created","listed":true,"macos":{"build":null,
    "latest":null,"newer":null,"version":null},"maintenance":{"state":"none"},"name":"vm-2",
    "power":{"state":"unknown","why":"The VM's runner did not answer."},"progress":null,
    "reach":{"reachable":false,"why":"vm-2's session keeper is not running"},"setup":null,"steps":["agent",
    "created","started","enrolled","installed","listed","keeper","paired","closed","shown","allowed","hidden",
    "ready"],"waiting":null}],"ok":true,"settings":"~/.config/atlas.toml"}
    """#

  /// The list beside a Second Login with no VM kept.
  static let listWithoutIt = #"""
    {"desktops":[{"default":true,"kind":"user","name":"main"}],"ok":true,"settings":"~/.config/atlas.toml"}
    """#

  /// A captured reply as the object it is.
  ///
  /// - Parameter reply: One of the replies above.
  /// - Returns: Its fields.
  /// - Throws: The failed requirement, when it is no object.
  static func object(_ reply: String) throws -> [String: Any] {
    try #require(try JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String: Any])
  }

  /// The VM's own entry in a captured list, as the command wrote it.
  ///
  /// - Parameter list: One of the lists above.
  /// - Returns: The entry's fields.
  /// - Throws: The failed requirement, when the list shows no VM.
  static func entry(in list: String) throws -> [String: Any] {
    let desktops = try #require(try object(list)["desktops"] as? [[String: Any]])
    return try #require(desktops.first { $0["kind"] as? String == "vm" })
  }

  /// A captured list as the window reads it.
  ///
  /// - Parameter list: One of the lists above.
  /// - Returns: The desktops it lists.
  /// - Throws: The failed requirement, when it does not read as a list.
  static func listing(_ list: String) throws -> DesktopListing {
    try #require(DesktopListing(json: Data(list.utf8)))
  }

  /// What the status reads as the VM being added beside a Second Login, from a captured `adding`.
  ///
  /// - Parameter adding: One of the `adding` objects above.
  /// - Returns: The VM as the facts name it.
  /// - Throws: The failed requirement, when the facts name none.
  static func named(_ adding: String) throws -> VMFacts {
    try #require(try besideHelper(adding: try object(adding)).adding)
  }
}
