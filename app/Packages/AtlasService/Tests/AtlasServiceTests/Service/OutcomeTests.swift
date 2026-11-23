import Foundation
import Testing

@testable import AtlasService

@Suite("Outcome")
struct OutcomeTests {
  @Test("a failure carries the code it names; a success carries none")
  func failureCode() {
    let held = Outcome.parse(
      status: 1,
      stdout: Data(),
      stderr: Data(#"{"ok": false, "code": "logout-held", "error": "Not yet"}"#.utf8)
    )
    #expect(!held.ok)
    #expect(held.code == "logout-held")
    #expect(held.isLogOutHeld)
    #expect(held.message == "Not yet")
    let done = Outcome.parse(status: 0, stdout: Data(#"{"ok": true}"#.utf8), stderr: Data())
    #expect(done.ok && done.code == nil)
    #expect(!done.isLogOutHeld)
  }

  @Test("a failure said after progress lines is read from its last line, with what to do next")
  func aFailureAfterProgressLinesIsReadFromItsLastLine() {
    let failed = Outcome.parse(status: 1, stdout: Data(), stderr: Data(Self.identityRefusal.utf8))
    #expect(!failed.ok)
    #expect(failed.isRead)
    #expect(failed.code == "identity")
    #expect(failed.message == Self.identityError)
    #expect(failed.next == "Open Atlas from where it was when its first VM was added.")
    #expect(
      String(decoding: failed.reply, as: UTF8.self)
        .hasPrefix(#"{"code":"identity""#),
      "the reply is the failure's line alone"
    )
  }

  @Test("output of progress lines alone holds no reply")
  func progressLinesAloneHoldNoReply() {
    let progress = #"{"progress":"Asking you in Atlas.app to allow adding the VM “vm”."}"# + "\n"
    let outcome = Outcome.parse(status: 1, stdout: Data(), stderr: Data(progress.utf8))
    #expect(!outcome.ok)
    #expect(!outcome.isRead)
  }

  /// What `atlas desktop add vm` said, as the person's run saw it.
  static let identityError =
    "The station's key was made by Atlas at another path, so this Atlas cannot use it and no VM is made. "
    + "Run Atlas from where it was when its first VM was added, or remove every VM first."

  /// The add's standard error: a progress line, then its refusal.
  static let identityRefusal =
    #"{"progress":"Asking you in Atlas.app to allow adding the VM “vm”."}"# + "\n"
    + #"{"code":"identity","error":""# + identityError
    + #"","next":"Open Atlas from where it was when its first VM was added.","ok":false,"uncertain":false}"#
    + "\n"
}
