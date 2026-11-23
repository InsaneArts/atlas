#if DEBUG
  import AppKit
  import AtlasUI
  import SwiftUI

  /// The renders of the guide beside the VM in Atlas VM's setup window, drawn here as Atlas VM draws it, for checking
  /// against the design: each sample at the guide's width and the window's height.
  enum VMGuideRender {
    /// 645: the window's height in the design, its title bar included.
    static let height: CGFloat = 645

    /// Draws every sample of the guide to a PNG named after it in `directory`, as `21-vm-guide-<n>.png` in the order
    /// the person meets them.
    ///
    /// - Parameters:
    ///   - directory: Where to write the PNGs.
    ///   - appearance: The appearance to draw them in, light or dark.
    /// - Returns: Whether every PNG was written.
    static func draw(to directory: String, appearance: NSAppearance?) -> Bool {
      let folder = URL(fileURLWithPath: directory)
      return PreviewStates.vmGuide
        .enumerated()
        .map { index, sample in
          PNG.write(
            VMGuideView(state: sample.value) { _ in },
            size: CGSize(width: VMGuideLayout.width, height: height),
            to: folder.appendingPathComponent("21-vm-guide-\(index + 1)-\(file(sample.name)).png"),
            appearance: appearance
          )
        }
        .allSatisfy { $0 }
    }

    /// A sample's name as a file's: lowercase, its spaces as hyphens.
    ///
    /// - Parameter name: The sample's name.
    /// - Returns: The file name's part.
    static func file(_ name: String) -> String {
      name.lowercased()
        .replacingOccurrences(of: " ", with: "-")
    }
  }
#endif
