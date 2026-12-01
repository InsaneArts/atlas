import AtlasService
import AtlasStatus
import AtlasUI

extension SettingsPresenter {
  /// The sidebar's Desktops row once the desktops are read and Second Login is not the one there is: with two or more,
  /// "Ready" under it unless one needs setup, which it names; with one VM, how it stands. Nil while Second Login is the
  /// one desktop, or none was read, when the row says how the helper stands.
  ///
  /// - Parameter snapshot: What the controller holds and reads.
  /// - Returns: The row, or nil.
  static func desktopsRow(_ snapshot: SettingsSnapshot) -> SettingsSidebarRow? {
    guard let listed = snapshot.desktops?.desktops, let first = listed.first else { return nil }
    guard listed.count > 1 else {
      guard first.kind == .vm else { return nil }
      let standing = DesktopStanding.of(first)
      let word =
        switch standing {
        case .needsSetup: SettingsWords.helperNeedsSetup
        case .maintenance: Words.standing(.maintenance) ?? SettingsWords.helperReady
        case .unknown: SettingsWords.helperConnecting
        case .ready, .running, .starting, .stopping, .stopped: SettingsWords.helperReady
        }
      return SettingsSidebarRow(page: .helper, title: SettingsWords.desktops, subtitle: word, tone: tone(standing))
    }
    let needing = listed.first { DesktopStanding.of($0).needsSetup }
    return SettingsSidebarRow(
      page: .helper,
      title: SettingsWords.desktops,
      subtitle: needing.map { SettingsWords.needsSetup(Words.title(of: $0)) } ?? SettingsWords.helperReady,
      tone: needing == nil ? .ready : .attention
    )
  }

  /// The cards at the top of Desktops: one for each desktop, in the settings' order, the selected one ringed, and the
  /// card of a VM not set up yet while another fits on this Mac. Before the desktops are read, Second Login's card
  /// alone, as the helper's status says it.
  ///
  /// - Parameter snapshot: What the controller holds and reads.
  /// - Returns: The cards.
  static func desktops(_ snapshot: SettingsSnapshot) -> SettingsDesktopsState {
    guard let list = snapshot.desktops, let selected = selectedDesktop(snapshot) else {
      let card = SettingsDesktopCard(
        id: "",
        title: Words.title(.secondLogin),
        line: secondLoginLine(snapshot.facts),
        tone: helperStanding(snapshot.facts).tone,
        isVM: false
      )
      return SettingsDesktopsState(cards: [card], selected: card.id, offersVM: snapshot.vmFits)
    }
    return SettingsDesktopsState(
      cards: list.desktops.map { card(of: $0, in: list, snapshot) },
      selected: selected.id,
      offersVM: snapshot.vmFits,
      addsAnotherVM: list.desktops.contains { $0.kind == .vm },
      notice: unlistedNotice(snapshot)
    )
  }

  /// The desktop selected on Desktops: the one the person selected while it is listed, else the default, else the
  /// first listed; nil while none was read.
  ///
  /// - Parameter snapshot: What the controller holds and reads.
  /// - Returns: The desktop, or nil.
  static func selectedDesktop(_ snapshot: SettingsSnapshot) -> DesktopList.Entry? {
    guard let listed = snapshot.desktops?.desktops else { return nil }
    return listed.first { $0.id == snapshot.session.selectedDesktop } ?? listed.first(where: \.isDefault)
      ?? listed.first
  }

  /// A desktop's card. Second Login says how the helper stands, with its screen's size, while it is the desktop Atlas
  /// shows, whose status the window reads; else how its newest status read stands. A VM says it is one, how it stands,
  /// and its screen's size while it runs.
  ///
  /// - Parameters:
  ///   - entry: The desktop.
  ///   - list: Every desktop, as last read.
  ///   - snapshot: What the controller holds and reads.
  /// - Returns: The card.
  static func card(
    of entry: DesktopList.Entry,
    in list: DesktopList,
    _ snapshot: SettingsSnapshot
  ) -> SettingsDesktopCard {
    let standing = DesktopStanding.of(entry)
    guard entry.kind == .vm else {
      let isShown = list.viewed.map { $0 == entry.id } ?? entry.isViewed
      return SettingsDesktopCard(
        id: entry.id,
        title: Words.title(of: entry),
        line: isShown ? secondLoginLine(snapshot.facts) : SettingsWords.secondLoginLine(standing),
        tone: isShown ? helperStanding(snapshot.facts).tone : tone(standing),
        isVM: false
      )
    }
    return SettingsDesktopCard(
      id: entry.id,
      title: Words.title(of: entry),
      line: SettingsWords.vmCardLine(
        standing: standing,
        display: standing == .running ? Words.size(entry.facts?.display) : nil
      ),
      tone: tone(standing),
      isVM: true
    )
  }

  /// Second Login's card line from the helper's status: how it stands, then its screen's size while it is known.
  ///
  /// - Parameter facts: What the rest of the app says now.
  /// - Returns: "Ready · 2560 × 1440"
  static func secondLoginLine(_ facts: SettingsFacts) -> String {
    [helperStanding(facts).word, Words.size(facts.status.overview.display)]
      .compactMap { $0 }
      .joined(separator: " · ")
  }

  /// What the last command said of a desktop no longer listed, such as its removal, which shows under the cards.
  ///
  /// - Parameter snapshot: What the controller holds and reads.
  /// - Returns: The note, or nil.
  static func unlistedNotice(_ snapshot: SettingsSnapshot) -> SettingsNote? {
    guard let id = snapshot.session.notice?.desktop, let listed = snapshot.desktops?.desktops,
      !listed.contains(where: { $0.id == id })
    else { return nil }
    return notice(snapshot, on: .page(.helper), busy: false, desktop: id)
  }

  /// A desktop's dot: green while agents can use it, blue while the person has a VM open for maintenance, orange while
  /// it needs setup, grey otherwise.
  ///
  /// - Parameter standing: How it stands.
  /// - Returns: The tone.
  static func tone(_ standing: DesktopStanding) -> StatusTone {
    switch standing {
    case .ready, .running: .ready
    case .maintenance: .link
    case .needsSetup: .attention
    case .starting, .stopping, .stopped, .unknown: .quiet
    }
  }
}
