import AsyncSupportTesting
import AtlasService
import AtlasServiceTesting
import AtlasUI
import Foundation
import Testing

@testable import AtlasApp

@Suite("Viewer sessions on other desktops")
@MainActor
struct ViewerSessionsElsewhereTests {
  /// The session on work, the VM shown.
  static let landing = "aaaa00000001"
  /// The session on Second Login, which is not shown.
  static let notes = "bbbb00000002"
  /// That session as the window knows it while work is shown: keyed by Second Login.
  static let notesThere = HostSessionList.key(notes, on: "second-login")

  /// Second Login, as a session on it names it.
  static let secondLogin = HostSessionDesktop(id: "second-login", key: "user", name: "second-login", kind: .user)
  /// The VM work, as a session on it names it.
  static let work = HostSessionDesktop(id: "work", key: "vm-work", name: "work", kind: .vm)

  /// What `sessions.json` lists while work is shown: atlas-landing acting there, and notes-sync typing in Notes on
  /// Second Login.
  static let list = HostSessionList(
    live: [
      ViewerStatus.HostSession(
        key: landing,
        name: "Claude Code · atlas-landing",
        host: .claude,
        hostLabel: "Claude Code",
        folder: "atlas-landing",
        state: .acting,
        latest: ViewerStatus.Activity(operation: "click", ok: true, says: "clicking “Take Control” in Opie"),
        desktop: work
      ),
      ViewerStatus.HostSession(
        key: notes,
        name: "Codex · notes-sync",
        host: .codex,
        hostLabel: "Codex",
        folder: "notes-sync",
        state: .acting,
        latest: ViewerStatus.Activity(operation: "type", ok: true, says: "typing in Notes"),
        desktop: secondLogin
      ),
    ],
    viewed: "work"
  )

  @Test("a session on another desktop says On Second Login and what it does, and offers no recovery or cleanup there")
  func aSessionOnAnotherDesktopSaysWhichDesktop() throws {
    var snapshot = try ViewerSnapshot.listing([
      hostSession(Self.landing, host: "claude", name: "Claude Code · atlas-landing", state: "acting")
    ])
    snapshot.desktops = DesktopLists.two(shown: "work")
    snapshot.panes.sessions.list = Self.list

    let working = ViewerPresenter.sessions(snapshot)
      .rows(.working)
    #expect(working.map(\.id) == [Self.landing, Self.notesThere], "the shown desktop's first")
    let row = try ViewerPresenterSessionMenuTests.row(Self.notesThere, snapshot)
    #expect(row.line == "On Second Login · Typing in Notes")
    #expect(row.help.contains("Desktop: Second Login"), "\(row.help)")
    #expect(try ViewerPresenterSessionMenuTests.row(Self.landing, snapshot).line.hasPrefix("On ") == false)
    #expect(ViewerPresenter.sessions(snapshot).liveCount == 2)
    #expect(ViewerPresenter.elsewhere(Self.notesThere, snapshot) == Self.secondLogin)
    #expect(ViewerPresenter.elsewhere(Self.landing, snapshot) == nil)

    snapshot.panes.sessions.list?.live[1].state = .needsYou
    let needing = try ViewerPresenterSessionMenuTests.row(Self.notesThere, snapshot)
    let items = ViewerPresenterSessionMenuTests.titles(needing.menu)
    #expect(!items.contains(HelperWords.recoverItem), "Recover acts on the desktop shown")
    #expect(!items.contains(ViewerWords.cleanUpSession))
    snapshot.session.chosenSession = .one(Self.notesThere)
    #expect(ViewerPresenter.chosenCleanup(snapshot) == nil)
  }

  @Test("a session that acted on both desktops is listed once on each, and one that never acted on its desktop is not")
  func eachDesktopListsItsOwnSessionsByTheSameRule() throws {
    var snapshot = try ViewerSnapshot.listing([
      hostSession(Self.landing, host: "claude", name: "Claude Code · atlas-landing", state: "idle")
    ])
    snapshot.desktops = DesktopLists.two(shown: "work")
    var list = Self.list
    list.live[0].state = .idle
    // The same agent session acted on Second Login too: its records there know it by the same key.
    var twin = list.live[0]
    twin.desktop = Self.secondLogin
    twin.actions = 4
    list.live[1].state = .idle
    list.live[1].actions = 0
    list.live.append(twin)
    list.sessions = [
      HostSessionRecord(key: Self.landing, name: "Claude Code · atlas-landing", host: .claude, actions: 2)
    ]
    snapshot.panes.sessions.list = list

    let sessions = ViewerPresenter.sessions(snapshot)
    let twinThere = HostSessionList.key(Self.landing, on: "second-login")
    #expect(sessions.rows(.idle).map(\.id) == [Self.landing, twinThere], "notes-sync never acted on Second Login")
    #expect(sessions.liveCount == 2, "the count is of the rows listed")
    #expect(try ViewerPresenterSessionMenuTests.row(twinThere, snapshot).line.hasPrefix("On Second Login"))
    #expect(ViewerPresenter.elsewhere(Self.landing, snapshot) == nil, "the shown desktop's keeps its own key")

    snapshot.panes.sessions.list?.live[1].state = .acting
    #expect(ViewerPresenter.sessions(snapshot).rows(.working).map(\.id) == [Self.notesThere], "busy, it is listed")
  }

  @Test("with one desktop no session names a desktop, as before")
  func withOneDesktopNoSessionNamesADesktop() throws {
    var snapshot = try ViewerSnapshot.listing([
      hostSession(Self.landing, host: "claude", name: "Claude Code · atlas-landing", state: "acting")
    ])
    let before = ViewerPresenter.sessions(snapshot)
    snapshot.desktops = DesktopLists.one
    snapshot.panes.sessions.list = HostSessionList(live: [Self.list.live[0]])
    snapshot.panes.sessions.list?.live[0].desktop = nil
    #expect(ViewerPresenter.sessions(snapshot).rows(.working) == before.rows(.working))
    #expect(snapshot.panes.sessions.list?.elsewhere.isEmpty == true)
  }

  @Test("picking a session on another desktop reads its Activity there and doesn't change the view")
  func pickingASessionOnAnotherDesktopKeepsTheView() async throws {
    let service = ScriptedService()
    service.desktopList = DesktopLists.two(shown: "work")
    service.sessionList = Self.list
    service.sessionList.sessions = [
      HostSessionRecord(key: Self.landing, name: "Claude Code · atlas-landing", host: .claude, actions: 1)
    ]
    service.sessionLogs[Self.notes] = ActivityLog(entries: [
      ActivityLog.Entry(id: "notes-row", says: "typed in Notes", ageSeconds: 2, session: Self.notes, verb: "type")
    ])
    let viewer = try await ViewerController.watching(service)
    await viewer.actions.desktops.read()
    try await settle("the list was never read") { viewer.panes.sessions.list?.viewed == "work" }

    viewer.send(.chooseSession(.one(Self.notesThere)))
    viewer.send(.show(.activity))
    try await settle("its Activity was never read on Second Login") {
      viewer.panes.activity.scope == .session(Self.notesThere)
    }

    #expect(service.activitySessions.last == Self.notes)
    #expect(service.activityDesktops.last == "second-login", "read where it acts")
    #expect(viewer.panes.activity.log?.entries.map(\.id) == ["notes-row"])
    #expect(viewer.panes.activity.log?.entries.map(\.session) == [Self.notesThere], "its rows are keyed as it is")
    #expect(!service.log.contains { $0.hasPrefix("view") }, "nothing switched the view")
    #expect(viewer.actions.desktops.list?.viewed == "work")
    #expect(viewer.desktopMoves == viewer.actions.desktops.moves)
    #expect(viewer.state.sidebar.helper.desktops.first(where: \.isViewed)?.id == "work")

    viewer.send(.chooseSession(.one(Self.landing)))
    try await settle("the shown desktop's session was never read") {
      viewer.panes.activity.scope == .session(Self.landing)
    }
    #expect(service.activityDesktops.last == .some(nil), "one on the desktop shown reads as before")
    viewer.close()
  }
}
