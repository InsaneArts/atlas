extension DesktopListing {
  /// The reply exactly as `crates/client/src/vm/listing.rs` writes it, as far as the setup window reads it.
  struct Reply: Decodable {
    /// One desktop listed: a Second Login, or a VM written as the status reply writes one.
    struct Desktop: Decodable {
      /// `user` or `vm`.
      let kind: String?
      /// The desktop read as a VM: a Second Login has none of a VM's fields.
      let vm: VMFacts.Reply

      private enum Key: String, CodingKey {
        case kind
      }

      /// Reads the desktop's kind, and the whole of it as a VM.
      ///
      /// - Parameter decoder: The decoder reading one desktop.
      /// - Throws: `DecodingError` when it is not an object, or a VM's field is of the wrong type.
      init(from decoder: any Decoder) throws {
        kind = try decoder.container(keyedBy: Key.self)
          .decodeIfPresent(String.self, forKey: .kind)
        vm = try VMFacts.Reply(from: decoder)
      }
    }

    /// The desktops, in the order listed.
    let desktops: [Desktop]?
  }
}
