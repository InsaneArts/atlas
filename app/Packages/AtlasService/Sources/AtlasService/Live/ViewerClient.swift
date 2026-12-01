import Foundation

/// The local viewer service, reached only through its capability URL (which
/// arrives on standard input, never in arguments). Requests carry the
/// service's own origin, as it requires.
public struct ViewerClient: ViewerService {
  /// How long a request may take, in seconds: 8, well beyond a picture's capture, short enough that a silent helper
  /// reads as unavailable soon.
  static let timeout: TimeInterval = 8
  /// The status the service answers while it is busy for a moment.
  static let busy = 503
  /// What a request that timed out says.
  static let lateReply = "The helper did not answer in time."

  /// The capability URL every route is under.
  let base: URL
  /// The service's own origin, which every request carries.
  let origin: String
  /// An ephemeral session that caches nothing.
  let session: URLSession
  /// This launch's secret, which the viewer service gave the app on its standard input and asks for on every request
  /// that only the person's app may make; kept in memory only, never printed. Nil sends none, as for a render.
  let appSecret: String?
  /// The header that carries ``appSecret``.
  static let secretHeader = "X-Atlas-App-Secret"
  /// The desktop the app views, which every request names; shared by every copy of this client.
  private(set) var viewed = ViewedDesktop()

  /// A client for `text`, which must be the service's local capability URL.
  ///
  /// - Parameters:
  ///   - text: The capability URL: `http://127.0.0.1:<port>/<secret>/`, surrounding whitespace allowed.
  ///   - appSecret: This launch's secret, sent on every request; none by default.
  ///   - session: The session requests go through; by default an ephemeral one that caches nothing and gives up
  ///     after ``timeout``. A test passes one of its own, answered by a scripted protocol.
  public init?(_ text: String, appSecret: String? = nil, session: URLSession? = nil) {
    guard let url = URL(string: text.trimmingCharacters(in: .whitespacesAndNewlines)),
      url.scheme == "http", url.host == "127.0.0.1", let port = url.port,
      url.absoluteString.hasSuffix("/")
    else { return nil }
    base = url
    origin = "http://127.0.0.1:\(port)"
    self.appSecret = appSecret
    if let session {
      self.session = session
    } else {
      let configuration = URLSessionConfiguration.ephemeral
      configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
      configuration.timeoutIntervalForRequest = Self.timeout
      self.session = URLSession(configuration: configuration)
    }
  }

  /// A request for `route`: a POST of `body` as JSON when there is one, else a GET.
  func request(
    _ route: String,
    body: (any Encodable & Sendable)? = nil,
    timeout: TimeInterval = ViewerClient.timeout
  ) throws -> URLRequest {
    var request = request(to: base.appendingPathComponent(route), timeout: timeout)
    if let body {
      request.httpMethod = "POST"
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
      let encoder = JSONEncoder()
      request.httpBody = try encoder.encode(body)
    }
    return request
  }

  /// `url` naming the desktop the app views, once the service named one, as `desktop=` its ID; a URL that names a
  /// desktop already, as a read of another desktop's session does, keeps it.
  ///
  /// - Parameter url: The route's full URL, query included.
  /// - Returns: The URL, its query naming the desktop.
  func named(_ url: URL) -> URL {
    guard let id = viewed.id,
      let encoded = id.addingPercentEncoding(withAllowedCharacters: Self.unreserved),
      var components = URLComponents(url: url, resolvingAgainstBaseURL: false)
    else { return url }
    let asked = components.percentEncodedQuery ?? ""
    let given = asked.split(separator: "&")
    guard !given.contains(where: { $0.hasPrefix("desktop=") }) else { return url }
    let query = [components.percentEncodedQuery, "desktop=\(encoded)"]
      .compactMap { $0 }
    components.percentEncodedQuery = query.joined(separator: "&")
    return components.url ?? url
  }

  /// This client, its requests naming the desktop `viewed` holds.
  ///
  /// - Parameter viewed: The desktop the app views.
  /// - Returns: The client.
  func viewing(_ viewed: ViewedDesktop) -> ViewerClient {
    var client = self
    client.viewed = viewed
    return client
  }

  /// A GET of `url`, which must be under the capability URL, carrying the service's origin and naming the desktop
  /// the app views.
  ///
  /// - Parameters:
  ///   - url: The route's full URL, query included.
  ///   - timeout: How long the reply may take, in seconds.
  /// - Returns: The request.
  func request(to url: URL, timeout: TimeInterval = ViewerClient.timeout) -> URLRequest {
    var request = URLRequest(url: named(url))
    request.timeoutInterval = timeout
    request.setValue(origin, forHTTPHeaderField: "Origin")
    if let appSecret { request.setValue(appSecret, forHTTPHeaderField: Self.secretHeader) }
    return request
  }

  /// Reads `status.json`.
  ///
  /// - Returns: The status, every missing field at its safe default.
  /// - Throws: ``StatusRefused`` when the service answered without a status, a transport error, or `DecodingError`
  ///   when the reply is not an object.
  public func status() async throws -> ViewerStatus {
    let (data, response) = try await session.data(for: request("status.json"))
    return try await Self.decodedReply { try Self.status(data, response: response) }
  }

  /// A `status.json` reply read: only a 200 carries a status; any other answer, such as a busy service's 503, is a
  /// refusal, never a status of empty defaults.
  ///
  /// - Parameters:
  ///   - data: The reply's body.
  ///   - response: The reply's response.
  /// - Returns: The status, every missing field at its safe default.
  /// - Throws: ``StatusRefused`` when the service is busy for a moment (a 503), the service's error for any other
  ///   reply that is not a 200, or `DecodingError` when its body is not an object.
  static func status(_ data: Data, response: URLResponse) throws -> ViewerStatus {
    let code = (response as? HTTPURLResponse)?.statusCode
    guard code == 200 else {
      let refusal = failure(data, fallback: "No status")
      guard code == busy else { throw refusal }
      throw StatusRefused(refusal.message)
    }
    let decoder = JSONDecoder()
    return try decoder.decode(ViewerStatus.self, from: data)
  }

  /// Reads `frame.png`, with what it was taken of from its headers.
  ///
  /// - Returns: The picture, its id, revision and display size.
  /// - Throws: ``ServiceError`` when the capture failed or a header is missing, or a transport error.
  public func frame() async throws -> Frame {
    let (data, response) = try await session.data(for: request("frame.png"))
    guard let http = response as? HTTPURLResponse else { throw ServiceError("No picture") }
    guard http.statusCode == 200 else { throw Self.failure(data, fallback: "Capture failed") }
    let header = { (name: String) in http.value(forHTTPHeaderField: name) }
    guard let id = header("X-Frame-Id"), !id.isEmpty,
      let revision = header("X-Session-Revision"), !revision.isEmpty,
      let width = header("X-Display-Width").flatMap(Double.init),
      let height = header("X-Display-Height").flatMap(Double.init),
      ViewerStatus.Size(width: width, height: height).isValid
    else { throw ServiceError.unknownScreenSize }
    return Frame(png: data, id: id, revision: revision, display: .init(width: width, height: height))
  }

  /// Posts to `control/acquire`.
  ///
  /// - Parameter frame: The id of the picture the person acts on.
  /// - Returns: The lease the service granted.
  /// - Throws: ``ServiceError`` when control is not granted.
  public func acquire(frame: String) async throws -> String {
    /// The request: the id of the picture acted on.
    struct Body: Encodable {
      /// The id of the picture the person acts on.
      let frame: String
    }
    /// The reply: the lease granted.
    struct Reply: Decodable {
      /// The lease the service granted.
      let lease: String
    }
    let data = try await post("control/acquire", Body(frame: frame))
    guard let reply = Self.decoded(Reply.self, from: data) else {
      throw ServiceError("Control was not granted")
    }
    return reply.lease
  }

  /// Posts to `control/renew`.
  ///
  /// - Parameters:
  ///   - lease: The lease to renew.
  ///   - frame: The id of the picture now shown.
  /// - Throws: ``ServiceError`` when the service refuses.
  public func renew(lease: String, frame: String) async throws {
    /// The request: the lease to renew, and the id of the picture now shown.
    struct Body: Encodable {
      /// The lease to renew.
      let lease: String
      /// The id of the picture now shown.
      let frame: String
    }
    _ = try await post("control/renew", Body(lease: lease, frame: frame))
  }

  /// Posts to `control/release`.
  ///
  /// - Parameter lease: The lease to end.
  /// - Throws: ``ServiceError`` when the service refuses.
  public func release(lease: String) async throws {
    /// The request: the lease to end.
    struct Body: Encodable {
      /// The lease to end.
      let lease: String
    }
    _ = try await post("control/release", Body(lease: lease))
  }

  /// Posts to `control/revoke`.
  ///
  /// - Throws: ``ServiceError`` when the service refuses.
  public func revoke() async throws {
    /// The request, with nothing in it.
    struct Body: Encodable {}
    _ = try await post("control/revoke", Body())
  }

  /// Posts to `control/hold`.
  ///
  /// - Parameter stopped: Whether agents stop.
  /// - Returns: The reply as a Stop's outcome; one with nothing left when the reply says nothing of it. A refusal that
  ///   names what each desktop's Stop came to is read as one too, so the desktops it did stop are not lost.
  /// - Throws: ``ServiceError`` when the service refuses without naming each desktop's.
  @discardableResult
  public func setStopped(_ stopped: Bool) async throws -> StopOutcome {
    /// The request: whether agents stop.
    struct Body: Encodable {
      /// Whether agents stop.
      let on: Bool
    }
    // A Resume of a VM may wait for its keeper and its guest: given longer, and said of no helper.
    let (data, response) =
      stopped
      ? try await posted("control/hold", Body(on: stopped))
      : try await posted("control/hold", Body(on: stopped), timeout: Self.resumeTimeout, late: Self.resumeLate)
    guard Self.acknowledged(data, response) else {
      guard let each = Self.decoded(StopOutcome.self, from: data), each.namesEachDesktop else {
        throw unsecured(Self.failure(data, fallback: "Request was refused"))
      }
      return each
    }
    guard let outcome = Self.decoded(StopOutcome.self, from: data) else {
      // A reply that does not read says no more than that agents are held as asked.
      var asked = StopOutcome()
      asked.held = stopped
      return asked
    }
    return outcome
  }

  /// Posts to `accounts/add`.
  ///
  /// - Parameters:
  ///   - app: The app's bundle identifier.
  ///   - name: The app's name.
  /// - Throws: ``ServiceError`` when the service refuses.
  public func addAccount(app: String, name: String) async throws {
    /// The request: the app by its bundle identifier and name.
    struct Body: Encodable {
      /// The app's bundle identifier.
      let id: String
      /// The app's name.
      let name: String
    }
    _ = try await post("accounts/add", Body(id: app, name: name))
  }

  /// Posts to `accounts/remove`.
  ///
  /// - Parameter account: The account.
  /// - Throws: ``ServiceError`` when the service refuses.
  public func removeAccount(_ account: ViewerStatus.Account) async throws {
    /// The request: the account by its kind, key and browser.
    struct Body: Encodable {
      /// `site` or `app`.
      let kind: String
      /// The site's domain, or the app's bundle identifier.
      let id: String
      /// For a site, the browser it was seen in.
      let browser: String?
    }
    _ = try await post(
      "accounts/remove",
      Body(kind: account.kind.rawValue, id: account.key, browser: account.browser)
    )
  }

  /// Posts to `input`.
  ///
  /// - Parameters:
  ///   - lease: The lease the input belongs to.
  ///   - frame: The id of the picture the input's coordinates refer to.
  ///   - actions: The actions, in order.
  /// - Throws: ``ServiceError`` when the service refuses.
  public func input(lease: String, frame: String, actions: [InputAction]) async throws {
    /// The request: the lease the input belongs to, the id of the picture its coordinates refer to, and the actions
    /// in order.
    struct Body: Encodable {
      /// The lease the input belongs to.
      let lease: String
      /// The id of the picture the input's coordinates refer to.
      let frame: String
      /// The actions, in order.
      let actions: [InputAction]
    }
    _ = try await post("input", Body(lease: lease, frame: frame, actions: actions))
  }

  /// POST `body` to `route`; the reply when it says `ok`, else its error.
  ///
  /// - Parameters:
  ///   - route: The route, under the capability URL.
  ///   - body: The request's JSON body.
  ///   - timeout: How long the reply may take, in seconds; ``timeout`` by default.
  ///   - late: What is said when no reply came in time; ``lateReply`` by default.
  /// - Returns: The reply's body.
  /// - Throws: ``ServiceError`` with the service's error, or `late` when no reply came in time.
  func post(
    _ route: String,
    _ body: some Encodable & Sendable,
    timeout: TimeInterval = ViewerClient.timeout,
    late: String = ViewerClient.lateReply
  ) async throws -> Data {
    let (data, response) = try await posted(route, body, timeout: timeout, late: late)
    guard Self.acknowledged(data, response) else {
      throw unsecured(Self.failure(data, fallback: "Request was refused"))
    }
    return data
  }

  /// POST `body` to `route`; the reply, whatever it says.
  ///
  /// - Parameters:
  ///   - route: The route, under the capability URL.
  ///   - body: The request's JSON body.
  ///   - timeout: How long the reply may take, in seconds; ``timeout`` by default.
  ///   - late: What is said when no reply came in time; ``lateReply`` by default.
  /// - Returns: The reply's body and response.
  /// - Throws: ``ServiceError`` with `late` when no reply came in time; any other error of the session's.
  func posted(
    _ route: String,
    _ body: some Encodable & Sendable,
    timeout: TimeInterval = ViewerClient.timeout,
    late: String = ViewerClient.lateReply
  ) async throws -> (Data, URLResponse) {
    do {
      return try await session.data(for: request(route, body: body, timeout: timeout))
    } catch let error as URLError where error.code == .timedOut {
      throw ServiceError(late)
    }
  }

  /// Whether a POST's reply says it worked: a 200 whose body says `ok`.
  ///
  /// - Parameters:
  ///   - data: The reply's body.
  ///   - response: The reply's response.
  /// - Returns: Whether it worked.
  static func acknowledged(_ data: Data, _ response: URLResponse) -> Bool {
    let ok = decoded(Acknowledgement.self, from: data)?.ok == true
    return (response as? HTTPURLResponse)?.statusCode == 200 && ok
  }

  /// A refusal as the person reads it: one for want of this launch's secret says how to get it back, never what the
  /// service said, which names no secret anyway.
  ///
  /// - Parameter refusal: The service's refusal.
  /// - Returns: The refusal to show.
  func unsecured(_ refusal: ServiceError) -> ServiceError {
    guard appSecret == nil, refusal.code == Self.permissionCode else { return refusal }
    return ServiceError(Self.noSecret, code: Self.permissionCode)
  }

  /// The code of a refusal for want of this launch's secret, among others.
  static let permissionCode = "permission"
  /// What a refusal for want of this launch's secret says.
  static let noSecret = "Atlas lost its private link to the helper's service. Quit Atlas and open it again."

  /// Every POST reply says whether it worked.
  private struct Acknowledgement: Decodable { let ok: Bool? }

  /// The service's own error in `data`, with its code, else `fallback`.
  static func failure(_ data: Data, fallback: String) -> ServiceError {
    /// A refusal: the service's error and its code, either of which may be missing.
    struct Reply: Decodable {
      /// The service's error, in words.
      let error: String?
      /// The error's code, such as the one for a helper still recovering.
      let code: String?
    }
    let reply = decoded(Reply.self, from: data)
    return ServiceError(reply?.error ?? fallback, code: reply?.code)
  }

  /// A reply decoded as `type`, or nil when it is not one.
  ///
  /// - Parameters:
  ///   - type: The reply's expected shape.
  ///   - data: The reply's body.
  /// - Returns: The decoded reply, or nil.
  static func decoded<T: Decodable>(_ type: T.Type, from data: Data) -> T? {
    let decoder = JSONDecoder()
    return try? decoder.decode(type, from: data)
  }
}
