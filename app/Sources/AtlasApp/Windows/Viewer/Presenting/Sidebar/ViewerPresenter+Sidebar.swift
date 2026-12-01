import AtlasService
import AtlasStatus
import AtlasUI
import Foundation

extension ViewerPresenter {
  /// The most icons All sessions stacks.
  static let mostStackedIcons = 3
  /// 20: the recent ended sessions the sidebar lists, plus the chosen session if it is older.
  static let mostEnded = 20

  /// The sidebar: hidden while the person hid it, else beside the card, until the window's width hides it
  /// (``ViewerState/fitted(_:)``); shown over the card while the toggle or Find showed it there; its search; the
  /// sessions; and the helper's health.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The sidebar.
  static func sidebar(_ snapshot: ViewerSnapshot) -> ViewerSidebarState {
    ViewerSidebarState(
      mode: snapshot.session.sidebarHidden ? .hidden : .full,
      overlay: snapshot.session.overlayShown,
      search: snapshot.session.search,
      sessions: sessions(snapshot),
      helper: helperLine(snapshot)
    )
  }

  /// The sidebar's sessions, always shown, however many are live: whose work shows, the first live sessions' icons
  /// stacked on All sessions with how many are listed, then each live session by what it does, in the service's order,
  /// one that never acted on its desktop, whichever desktop that is, listed only while it is busy:
  /// those that need the person under Needs you, first and only while one does, those acting or waiting their turn
  /// under Working, and the rest under Idle; the status's sessions first, then those it had no room to list, from the
  /// last read of the list. Then the sessions that list says ended, newest first, the recent ``mostEnded`` plus any
  /// older chosen session, counted under
  /// Ended and listed only while it is open, but for the chosen one, which stays listed under the folded heading. An
  /// open search keeps only the sessions whose name or line holds its query, and a section left with none folds away.
  /// An older service that offers no list gives the status's sessions alone and no Ended.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The sessions.
  static func sessions(_ snapshot: ViewerSnapshot) -> ViewerSessionsState {
    let chosen = snapshot.shownSessions
    let current = currentSessions(snapshot)
    let live = current.filter(StatusReading.isRelevant)
    // The rows drawn: a session that never acted on its desktop has none, and is neither counted nor stacked.
    let listed = live.filter { isBusy($0) || !neverActed($0, snapshot) }
    let liveKeys = Set(live.map(\.key))
    let currentEnds = current.filter {
      $0.state == .ended && !StatusReading.isRelevant($0)
    }
    let currentEndKeys = Set(currentEnds.map(\.key))
    let history =
      currentEnds.map { session in
        var record =
          snapshot.panes.sessions.record(session.key)
          ?? HostSessionRecord(key: session.key, name: session.name, host: session.host)
        record.state = .ended
        record.endedAt = session.endedAt
        return record
      }
      + (snapshot.panes.sessions.list?.sessions ?? [])
      .filter { $0.isEnded && !liveKeys.contains($0.key) && !currentEndKeys.contains($0.key) }
    let ended = history.filter { !neverActed($0.key, snapshot) || chosen == .one($0.key) }
      .enumerated()
      .filter { $0.offset < mostEnded || chosen == .one($0.element.key) }
      .map(\.element)
    let icons =
      listed
      .filter(\.isLive)
      .prefix(mostStackedIcons)
      .map { $0.host.icon }
    let query = snapshot.session.search.query
    var groups = [ViewerSessionSection.needsYou, .working, .idle]
      .map { section in
        let rows =
          listed
          .filter { self.section(of: $0.state) == section }
          .map { sessionRow($0, snapshot) }
          .filter { matches($0, query: query, snapshot) }
        return ViewerSessionGroup(section, rows: rows)
      }
      .filter { !$0.rows.isEmpty }
    let endedRows = ended.map { endedRow($0, snapshot) }
      .filter { matches($0, query: query, snapshot) }
    let endedShown = snapshot.session.endedShown
    if !endedRows.isEmpty {
      let drawn = endedShown ? endedRows : endedRows.filter { chosen == .one($0.id) }
      groups.append(ViewerSessionGroup(.ended, rows: drawn))
    }
    return ViewerSessionsState(
      // The Screen draws no row chosen; choosing one opens its Activity.
      chosen: snapshot.session.place == .activity ? chosen : nil,
      icons: icons,
      liveCount: listed.filter(\.isLive).count,
      groups: groups,
      endedCount: endedRows.count,
      endedShown: endedShown
    )
  }

  /// The section a live session is listed under, by its state.
  ///
  /// - Parameter state: The session's state.
  /// - Returns: Needs you, Working while it acts or waits, else Idle.
  static func section(of state: HostSessionState) -> ViewerSessionSection {
    switch state {
    case .needsYou: .needsYou
    case .acting, .waiting: .working
    case .idle, .ended: .idle
    }
  }

  /// The badge on a session's icon, by its state: acting, waiting its turn, or needing the person; none while idle.
  ///
  /// - Parameter state: The session's state.
  /// - Returns: The badge, or nil.
  static func badge(of state: HostSessionState) -> SessionBadge? {
    switch state {
    case .acting: .acting
    case .waiting: .waiting
    case .needsYou: .needsYou
    case .idle, .ended: nil
    }
  }

  /// A live session's row: its icon and badge, its title from its project or agent, what it does now while it works,
  /// or its agent and start while it is quiet, its tooltip and its menu; while its work is cleaned up, "Cleaning up…"
  /// with a spinner in the badge's place. A session on another desktop than the one shown says which first, and its
  /// facts and menu are its own: nothing of the shown desktop's records, recovery or cleanup.
  ///
  /// - Parameters:
  ///   - session: The session, as the status or the list has it.
  ///   - snapshot: What the controller holds.
  /// - Returns: The row.
  private static func sessionRow(_ session: ViewerStatus.HostSession, _ snapshot: ViewerSnapshot) -> ViewerSessionRow {
    let (_, agent, project, _) = sessionHead(.session(session.key), snapshot)
    let desktop = elsewhere(session, snapshot)
    let doing =
      isBusy(session)
      ? ViewerWords.sessionRowLine(
        session,
        line: snapshot.reading.statusReading.line(of: session),
        now: snapshot.date,
        noun: desktop.map(DesktopNoun.of) ?? snapshot.noun
      )
      : quietLine(agent: agent, project: project, started: session.startedAt, snapshot)
    let line = desktop.map { ViewerWords.onDesktop(Words.title(of: $0), doing: doing) } ?? doing
    let record = desktop == nil ? snapshot.panes.sessions.record(session.key) : nil
    let place = desktop.map { [Fact(name: ViewerWords.desktopFact, value: Words.title(of: $0))] } ?? []
    return row(
      session.key,
      icon: session.host.icon,
      name: sessionTitle(agent: agent, project: project),
      line: line,
      badge: badge(of: session.state),
      facts: sessionFacts(session, record: record, snapshot) + place,
      onShown: desktop == nil,
      snapshot
    )
  }

  /// An ended session's row, which the sidebar draws on one line: its icon, its title from its project or agent, and
  /// when it started, with no badge; its agent and the day and time it started in its tooltip and for VoiceOver; and
  /// its menu.
  ///
  /// - Parameters:
  ///   - record: The session, as the list has it.
  ///   - snapshot: What the controller holds.
  /// - Returns: The row.
  private static func endedRow(_ record: HostSessionRecord, _ snapshot: ViewerSnapshot) -> ViewerSessionRow {
    let (_, agent, project, _) = sessionHead(.session(record.key), snapshot)
    return row(
      record.key,
      icon: record.host.icon,
      name: sessionTitle(agent: agent, project: project),
      line: endedLine(started: record.startedAt, snapshot),
      started: startedLine(agent: agent, project: project, started: record.startedAt, snapshot),
      badge: nil,
      facts: sessionFacts(nil, record: record, snapshot),
      snapshot
    )
  }

  /// A session's row from what it shows: while its work is cleaned up, "Cleaning up…" in place of its line and a
  /// spinner in place of its badge; its tooltip with every fact and what its last cleanup did; and its menu. An ended
  /// row's tooltip and VoiceOver label give its agent and start in place of its short line.
  ///
  /// - Parameters:
  ///   - key: The session's key.
  ///   - icon: The host's icon.
  ///   - name: The session's name.
  ///   - line: What it last did, or when it started once it ended.
  ///   - started: An ended session's agent and the day and time it started; nil for a live one.
  ///   - badge: What it does now.
  ///   - facts: Every fact about it.
  ///   - onShown: Whether it acts on the desktop shown, whose recovery and cleanup its menu offers; it does by default.
  ///   - snapshot: What the controller holds.
  /// - Returns: The row.
  private static func row(
    _ key: String,
    icon: RowIcon,
    name: String,
    line: String,
    started: String? = nil,
    badge: SessionBadge?,
    facts: [Fact],
    onShown: Bool = true,
    _ snapshot: ViewerSnapshot
  ) -> ViewerSessionRow {
    // Terminal's session has no key a cleanup can name.
    let cleaning = !key.isEmpty && snapshot.session.cleanup.isBusy(for: key)
    let shownLine = cleaning ? ViewerWords.cleaningUpLine : line
    let told = started.map { [$0, cleaning ? ViewerWords.cleaningUpLine : ""] } ?? [shownLine]
    let receipt =
      snapshot.session.cleanup.receipts[key]
      .map(cleanupReceipt) ?? []
    return ViewerSessionRow(
      id: key,
      icon: icon,
      name: name,
      line: shownLine,
      badge: cleaning ? nil : badge,
      isCleaningUp: cleaning,
      help: sessionHelp(name: name, lines: told, facts: facts, receipt: receipt),
      menu: sessionMenu(key: key, needsYou: badge == .needsYou, onShown: onShown, facts: facts, snapshot),
      accessibilityLabel: ([name] + told)
        .filter { !$0.isEmpty }
        .joined(separator: ", ")
    )
  }

  /// Whether a session works now, waits for the helper or needs the person, so its line says what it is doing and it
  /// keeps its row whatever it did before.
  ///
  /// - Parameter session: The session.
  /// - Returns: Whether it does.
  static func isBusy(_ session: ViewerStatus.HostSession) -> Bool {
    [.acting, .waiting, .needsYou].contains(session.state) || session.holdsHelper
  }

  /// Whether a row is kept by the search: every row while there is no query, else one whose name, line or agent
  /// holds it, ignoring case.
  ///
  /// - Parameters:
  ///   - row: The row.
  ///   - query: The query.
  ///   - snapshot: What the controller holds.
  /// - Returns: Whether it is kept.
  static func matches(_ row: ViewerSessionRow, query: String, _ snapshot: ViewerSnapshot) -> Bool {
    let query = query.trimmingCharacters(in: .whitespaces)
    guard !query.isEmpty else { return true }
    return [row.name, row.line, sessionHead(.session(row.id), snapshot).agent]
      .contains { $0.localizedCaseInsensitiveContains(query) }
  }
}
