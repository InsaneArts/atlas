import Foundation
import Testing

@testable import AtlasService

@Suite("HostSessionList")
struct HostSessionListTests {
  /// A `sessions.json` body decoded.
  ///
  /// - Parameter body: The body's JSON.
  /// - Returns: The list.
  /// - Throws: A decoding error when the body is not an object.
  func list(_ body: String) throws -> HostSessionList {
    try JSONDecoder()
      .decode(HostSessionList.self, from: Data(body.utf8))
  }

  @Test("an ended session reads what it made, and an odd entry is dropped while the rest are kept")
  func anEndedSessionReadsWhatItMade() throws {
    let reading = try list(
      """
      {"ok": true, "sessions": [
        {"key": "a1", "host": "pi", "hostLabel": "Pi", "name": "Pi · notes-sync", "folder": "notes-sync",
         "startedAt": 1793163000000, "lastSeenAt": 1793168100000, "endedAt": 1793168160000,
         "state": "ended", "actions": 6,
         "apps": [{"name": "Notes", "copied": false}, {"copied": true}, 3],
         "copies": [{"app": "Notes"}],
         "plans": [{"phase": "applied", "madeAt": 1793163300000, "canRollBack": true}, {"phase": "rolledSideways"}],
         "installs": ["Probe", 5, ""], "cleanup": "incomplete",
         "screenshots": ["1793163300000000000-capture.png", 4, ""]},
        {"host": "codex", "name": "Codex · opie"},
        "not a session"
      ]}
      """
    )
    let record = try #require(reading.sessions.first)
    #expect(reading.sessions.count == 1)
    #expect(record.state == .ended && record.endedAt == Date(timeIntervalSince1970: 1_793_168_160))
    #expect(record.apps == [HostSessionApp(name: "Notes")])
    #expect(record.copies == [HostSessionCopy(app: "Notes")])
    #expect(record.plans.map(\.phase) == [.applied, .unknown])
    #expect(record.plans.first?.canRollBack == true)
    #expect(record.screenshots == ["1793163300000000000-capture.png"])
    #expect(record.installs == ["Probe"])
    #expect(record.cleanup == .incomplete)
  }

  @Test("with more than one desktop each live session names its own, and those on another one are kept apart")
  func eachLiveSessionNamesItsDesktop() throws {
    let reading = try list(
      """
      {"ok": true, "viewed": "work", "sessions": [], "live": [
        {"key": "a1", "name": "Claude Code · atlas-landing", "host": "claude", "state": "acting",
         "desktop": {"id": "work", "key": "vm-work", "name": "work", "kind": "vm"}},
        {"key": "b2", "name": "Codex · notes-sync", "host": "codex", "state": "acting", "actions": 3,
         "desktop": {"id": "second-login", "key": "user", "name": "second-login", "kind": "user"}},
        {"key": "a1", "name": "Claude Code · atlas-landing", "host": "claude", "actions": 0,
         "desktop": {"id": "second-login", "key": "user", "name": "second-login", "kind": "user"}},
        {"key": "c3", "name": "Pi · odd", "host": "pi", "desktop": {"key": "user"}}
      ]}
      """
    )
    #expect(reading.viewed == "work")
    #expect(reading.live.map(\.key) == ["a1", "b2", "a1", "c3"], "a desktop without an ID drops the desktop alone")
    let secondLogin = HostSessionDesktop(id: "second-login", key: "user", name: "second-login", kind: .user)
    #expect(reading.live[1].desktop == secondLogin)
    #expect(reading.live[3].desktop == nil)
    #expect(reading.live[1].actions == 3 && reading.live[0].actions == nil)
    // A session that acted on both desktops is two: each keyed by its desktop, its records' key kept.
    #expect(reading.elsewhere.map(\.key) == ["second-login/b2", "second-login/a1"])
    #expect(reading.elsewhere.map { HostSessionList.recordKey($0.key) } == ["b2", "a1"])
    #expect(HostSessionList.recordKey("a1") == "a1" && HostSessionList.recordKey("") == "")
    #expect(HostSessionList.recordKey(HostSessionList.key("", on: "work")).isEmpty, "Terminal's key stays empty")
    #expect(reading.onViewed.map(\.key) == ["a1", "c3"])

    let one = try list(#"{"ok": true, "live": [{"key": "a1", "name": "Pi · notes", "host": "pi"}]}"#)
    #expect(one.viewed == nil && one.elsewhere.isEmpty)
    #expect(one.onViewed.map(\.key) == ["a1"])
  }

  @Test("a session from an older service has nothing installed and no unfinished cleanup")
  func anOlderSessionHasNoInstalls() throws {
    let reading = try list(#"{"ok": true, "sessions": [{"key": "a1", "name": "Pi · notes-sync", "cleanup": null}]}"#)
    let record = try #require(reading.sessions.first)
    #expect(record.installs.isEmpty)
    #expect(record.cleanup == nil)
  }

  @Test("a session keeps how many of each action and app it did, dropping odd counts")
  func aSessionKeepsItsCounts() throws {
    let reading = try list(
      """
      {"ok": true, "sessions": [{"key": "a1", "name": "Codex · notes",
        "counts": {"type": 4, "key": 2, "click": "many", "scroll": -1, "": 3},
        "appCounts": {"TextEdit": 6, "Notes": 0}}]}
      """
    )
    let record = try #require(reading.sessions.first)
    #expect(record.counts == ["type": 4, "key": 2])
    #expect(record.appCounts == ["TextEdit": 6])
    let older = try list(#"{"ok": true, "sessions": [{"key": "a1", "name": "Pi · notes-sync", "counts": [1]}]}"#)
    #expect(older.sessions.first?.counts.isEmpty == true)
  }

  @Test("a body with no list has no sessions")
  func aBodyWithNoListHasNone() throws {
    let reading = try list(#"{"ok": true, "sessions": "none"}"#)
    #expect(reading.sessions.isEmpty)
    #expect(reading.live.isEmpty, "an older service sends no live sessions")
  }

  @Test("every live session reads in the status's shape and order, an odd one dropped")
  func everyLiveSessionReads() throws {
    let reading = try list(
      """
      {"ok": true, "sessions": [], "live": [
        {"key": "b2", "host": "codex", "hostLabel": "Codex", "name": "Codex · opie", "state": "waiting",
         "waitingFor": "helper", "waitingSeconds": 4, "started": 1793163000000, "live": true},
        {"host": "pi"},
        {"key": "", "host": "none", "name": "Terminal", "state": "idle"}
      ]}
      """
    )
    let keys = reading.live.map(\.key)
    #expect(keys == ["b2", ""])
    let codex = try #require(reading.live.first)
    #expect(codex.state == .waiting && codex.waitingFor == .helper && codex.waitingSeconds == 4)
    #expect(codex.startedAt == Date(timeIntervalSince1970: 1_793_163_000))
  }

  @Test("a session ended by its state or its time, and left work by what it made or an unfinished cleanup")
  func aSessionEndedAndLeftWork() {
    let quiet = HostSessionRecord(key: "a1", name: "Pi · notes", host: .pi)
    #expect(!quiet.isEnded && !quiet.leftWork)
    #expect(HostSessionRecord(key: "a1", name: "Pi · notes", host: .pi, state: .ended).isEnded)
    #expect(HostSessionRecord(key: "a1", name: "Pi · notes", host: .pi, endedAt: .distantPast).isEnded)
    #expect(
      HostSessionRecord(key: "a1", name: "Pi · notes", host: .pi, copies: [HostSessionCopy(app: "Opie")]).leftWork
    )
    #expect(HostSessionRecord(key: "a1", name: "Pi · notes", host: .pi, installs: ["Probe"]).leftWork)
    #expect(HostSessionRecord(key: "a1", name: "Pi · notes", host: .pi, cleanup: .incomplete).leftWork)
    #expect(!HostSessionRecord(key: "a1", name: "Pi · notes", host: .pi, cleanup: .complete).leftWork)
  }
  @Test("the current list retains ended attention and work with truthful lifetimes")
  func theCurrentListRetainsEndedAttentionAndWork() throws {
    let data = Data(
      #"{"live":[{"key":"a","name":"Codex","state":"needsYou","ended":1000,"live":true},{"key":"b","name":"Pi","state":"acting","ended":2000,"workInProgress":true}]}"#
        .utf8
    )
    let list = try JSONDecoder()
      .decode(HostSessionList.self, from: data)
    #expect(list.live.map(\.isLive) == [false, false])
    #expect(list.live.map(\.state) == [.needsYou, .acting])
    #expect(list.live.last?.workInProgress == true)
  }

  @Test("a missing live list remains empty")
  func aMissingLiveListRemainsEmpty() throws {
    let list = try JSONDecoder()
      .decode(HostSessionList.self, from: Data("{}".utf8))
    #expect(list.live.isEmpty)
  }

}
