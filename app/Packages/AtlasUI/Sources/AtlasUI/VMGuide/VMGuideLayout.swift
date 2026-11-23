import CoreGraphics

/// The guide's own measures beside the VM, which no other view shares.
public enum VMGuideLayout {
  /// 300: the guide's width, in the window's own chrome beside the VM.
  public static let width: CGFloat = 300
  /// 40: above the guide's label, clear of the window's title bar.
  static let top: CGFloat = 40
  /// 20: the guide's side and bottom inset.
  static let inset = Spacing.xl
  /// 4: below the label over the title.
  static let label = Spacing.xs
  /// 6: below the title, above its line.
  static let title = Spacing.xsPlus
  /// 16: above the steps.
  static let steps = Spacing.l
  /// 12: above the footnote under the steps.
  static let note = Spacing.m
  /// 14: above the card, the restart's line and the words once done.
  static let block = Spacing.mPlus
  /// 2: how far the lines under the steps sit in from their edge.
  static let lineInset = Spacing.half
  /// 10: between the restart's spinner and its words.
  static let spinnerGap = Spacing.sPlus
  /// 14: the card's inset above and below.
  static let cardVertical = Spacing.mPlus
  /// 12: the card's side inset.
  static let cardHorizontal = Spacing.m
  /// 3: below the card's title, above its line.
  static let cardLine: CGFloat = 3
  /// 12: above the card's button or its name and password.
  static let cardAction = Spacing.m
  /// 10: above the card's link.
  static let cardLink = Spacing.sPlus
  /// 8: above the card's small print, and around each of its name and password.
  static let cardSmall = Spacing.s
  /// 7: above and below each of the card's name and password.
  static let credentialVertical: CGFloat = 7
  /// 5: between the password's groups, read apart and typed whole.
  static let groupGap: CGFloat = 5
}
