/// The panel's row of buttons, the actions on the agent: Stop while an agent works, or Resume once the person stopped
/// agents, in a secondary slot, then the one main action filling the row. The picture's pause sits on the picture and
/// ⋯ in the header.
public struct PanelControls: Equatable, Sendable {
  /// The secondary button before the main action: Stop while an agent works, Resume once agents are stopped; nil shows
  /// none.
  public var agent: ViewerAgentButton?
  /// Stop's or Resume's tooltip: the menu item's title and its shortcut, as the main window's button says it.
  public var agentHelp: String
  /// The one thing to do next.
  public var main: PanelMainButton
  /// A second action in Stop's slot while no agent button shows, such as End Maintenance while a VM is open for the
  /// person's maintenance; nil shows none.
  public var secondary: PanelMainButton?

  /// Creates the row.
  ///
  /// - Parameters:
  ///   - agent: Stop or Resume before the main action; none by default.
  ///   - agentHelp: Its tooltip; none by default.
  ///   - main: The one thing to do next.
  ///   - secondary: A second action in Stop's slot while no agent button shows; none by default.
  public init(
    agent: ViewerAgentButton? = nil,
    agentHelp: String = "",
    main: PanelMainButton,
    secondary: PanelMainButton? = nil
  ) {
    self.agent = agent
    self.agentHelp = agentHelp
    self.main = main
    self.secondary = secondary
  }
}
