import SwiftUI

/// The card under the steps while a permission is turned on, for macOS's administrator prompt in the VM: Fill In, which
/// types the name and password where the person clicked, and a small link that shows them to type by hand, with Hide.
struct VMGuideAdminCard: View {
  /// The administrator, its password in groups while shown.
  let admin: VMGuideAdmin
  /// Receives the card's events.
  let send: @MainActor (VMGuideEvent) -> Void

  /// The title and its line, then Fill In and the link, or the name and password with Hide.
  var body: some View {
    VStack(alignment: .leading, spacing: .zero) {
      Text("macOS asks for an administrator.")
        .textStyle(.body, weight: .semibold)
        .foregroundStyle(Color.textPrimary)
      Text(
        admin.password == nil
          ? "Click the Name field in the VM, then Fill In." : "Type this name and password in the VM."
      )
      .textStyle(.callout)
      .foregroundStyle(Color.textSecondary)
      .fixedSize(horizontal: false, vertical: true)
      .padding(.top, VMGuideLayout.cardLine)
      if let password = admin.password {
        credentials(password)
      } else {
        fillIn
      }
    }
    .padding(.vertical, VMGuideLayout.cardVertical)
    .padding(.horizontal, VMGuideLayout.cardHorizontal)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(
      RoundedRectangle(cornerRadius: Radius.large, style: .continuous)
        .fill(Color.fillGroup)
    )
    .overlay(
      RoundedRectangle(cornerRadius: Radius.large, style: .continuous)
        .strokeBorder(Color.strokeContent, lineWidth: Stroke.hairline)
    )
  }

  /// What the card says once Fill In found a character it could not type, and typed nothing.
  static let cannotFill = "Fill In couldn’t type this. Show the password and type it."

  /// Fill In, the width of the card, why it typed nothing when it could not, and the link under it.
  private var fillIn: some View {
    VStack(spacing: .zero) {
      Button("Fill In") { send(.fillIn) }
        .buttonStyle(.capsule(size: .small, fill: true))
        .padding(.top, VMGuideLayout.cardAction)
      if admin.cannotFill {
        Note(text: Self.cannotFill, tone: .attention)
          .padding(.top, VMGuideLayout.cardSmall)
      }
      Button("Show the password") { send(.showPassword) }
        .buttonStyle(.textLink)
        .padding(.top, VMGuideLayout.cardLink)
    }
    .frame(maxWidth: .infinity)
  }

  /// The name and the password, in its groups, with Hide, then how to type it.
  ///
  /// - Parameter password: The password, in its groups.
  /// - Returns: The rows and the small print.
  private func credentials(_ password: [String]) -> some View {
    VStack(alignment: .leading, spacing: .zero) {
      VStack(spacing: .zero) {
        VMGuideCredential(key: "Name", groups: [admin.name])
        SeparatorLine()
          .padding(.horizontal, VMGuideLayout.cardHorizontal - Spacing.half)
        VMGuideCredential(key: "Password", groups: password) {
          Button("Hide") { send(.hidePassword) }
            .buttonStyle(.capsule(.secondary, size: .row))
        }
      }
      .background(
        RoundedRectangle(cornerRadius: Radius.small, style: .continuous)
          .fill(Color.fillGroupInset)
      )
      .padding(.top, VMGuideLayout.cardAction)
      Text("Type it without spaces.")
        .textStyle(.caption)
        .foregroundStyle(Color.textTertiary)
        .padding(.top, VMGuideLayout.cardSmall)
    }
  }
}

#if DEBUG
  #Preview("Fill In") {
    VMGuideAdminCard(admin: PreviewStates.vmGuideAdmin) { _ in }
      .frame(width: VMGuideLayout.width - VMGuideLayout.inset * 2)
      .sampleSurface()
  }

  #Preview("Shown") {
    VMGuideAdminCard(admin: PreviewStates.vmGuideAdminShown) { _ in }
      .frame(width: VMGuideLayout.width - VMGuideLayout.inset * 2)
      .sampleSurface()
  }
#endif
