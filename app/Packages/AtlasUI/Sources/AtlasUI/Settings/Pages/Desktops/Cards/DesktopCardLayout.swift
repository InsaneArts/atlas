import CoreGraphics

/// The desktop cards' own measures, as Desktops draws them: two columns 12 apart, each card at least 60 tall on a
/// group's fill, its symbol on a 30-point tile, and the selected one ringed 2 outside its edge.
enum DesktopCardLayout {
  /// 2: the cards across.
  static let columns = 2
  /// 12: between two cards, across and down.
  static let gap = Spacing.m
  /// 2: round the grid, so the selected card's ring stands clear of the page's edges.
  static let gridInset = Spacing.half
  /// 60: the least a card stands.
  static let minHeight: CGFloat = 60
  /// 12: a card's inset at its sides.
  static let inset = Spacing.m
  /// 10: between a card's tile, its words and its button.
  static let spacing = Spacing.sPlus
  /// 1: between a card's title and its line.
  static let lineGap = Spacing.hairline
  /// 12: a card's corner, a group's.
  static let radius = Radius.large
  /// 30: the tile its symbol stands on.
  static let tile = IconSize.l
  /// 7: the tile's corner.
  static let tileRadius: CGFloat = 7
  /// 9: the status dot on the tile's corner.
  static let dot: CGFloat = 9
  /// 1.5: the card's ground round the dot.
  static let dotRing = Stroke.emphasis
  /// 2: how far the dot stands past the tile's corner.
  static let dotOverhang = Spacing.half
  /// 2: between a selected card's edge and its ring, in the card's ground.
  static let ringGap = Spacing.half
  /// 2: the selected card's ring.
  static let ring = Stroke.thick

  /// The corner of the selected card's ring: the card's, grown by the gap and the ring.
  static var ringRadius: CGFloat { radius + ringGap + ring }
}
