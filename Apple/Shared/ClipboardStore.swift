import Foundation

struct ClipboardFailure: Codable, LocalizedError, Sendable {
    let code: String
    let message: String

    var errorDescription: String? { message }

    var localized: Self {
        let description: String
        switch code {
        case "notReady", "storage": description = Self.storage.message
        case "unsupported": description = Self.unsupported.message
        case "notFound": description = "该条目已被删除。"
        case "tooLarge": description = Self.tooLarge.message
        case "insufficientSpace": description = "设备存储空间不足，请清理后再试。"
        case "busy": description = "另一批内容正在写入，请稍后重试。"
        case "cleared": description = "历史已清空，请重新分享或粘贴。"
        case "readOnly": description = "当前入口无法写入历史。"
        case "io": description = "暂时无法读取或保存该项。"
        default: description = "暂时无法完成操作。"
        }
        return Self(code: code, message: description)
    }

    static let storage = Self(code: "storage", message: "暂时无法打开剪贴历史。")
    static let unsupported = Self(code: "unsupported", message: "来源未提供可读取的文字或图片。")
    static let tooLarge = Self(code: "tooLarge", message: "图片过大，无法在此处处理。")
}

struct ClipboardState: Decodable, Sendable {
    let version: Int64
    let epoch: Int64
    let keyboardCapture: Bool
    let appCapture: Bool
}

struct Clip: Decodable, Sendable {
    let id: Int64
    let kind: String
    let savedAt: Double
    let sizeBytes: Int
    let preview: String
    let width: Int?
    let height: Int?
    let text: String?
}

struct ClipPage: Decodable, Sendable {
    let items: [Clip]
    let nextCursor: Int64?
    let version: Int64
}

struct ClipSave: Decodable, Sendable {
    let saved: Int
    let version: Int64
}

struct ClipImage: Decodable, Sendable {
    let uti: String
    let sizeBytes: Int
}

struct ClipImport: Encodable, Sendable {
    let ordinal: Int
    let kind: String
    let text: String?
    let path: String?
    let thumbnailPath: String?
    let uti: String?
    let width: Int?
    let height: Int?

    init(ordinal: Int, text: String) {
        self.ordinal = ordinal
        self.kind = "text"
        self.text = text
        self.path = nil
        self.thumbnailPath = nil
        self.uti = nil
        self.width = nil
        self.height = nil
    }

    init(ordinal: Int, image: URL, thumbnail: URL, uti: String, width: Int, height: Int) {
        self.ordinal = ordinal
        self.kind = "image"
        self.text = nil
        self.path = image.path
        self.thumbnailPath = thumbnail.path
        self.uti = uti
        self.width = width
        self.height = height
    }
}

enum ClipSource: String, Sendable {
    case app, keyboard, share
}

actor ClipboardStore {
    private struct Envelope<Value: Decodable>: Decodable {
        let ok: Value?
        let error: ClipboardFailure?
    }

    private struct SaveRequest: Encodable {
        let op = "save"
        let batchId: String
        let epoch: Int64
        let source: String
        let automatic: Bool
        let items: [ClipImport]
    }

    private let readOnly: Bool

    init(readOnly: Bool = false) {
        self.readOnly = readOnly
    }

    func state() throws -> ClipboardState {
        try request(["op": "state"])
    }

    func list(kind: String? = nil, query: String = "", before: Int64? = nil, limit: Int = 30) throws -> ClipPage {
        var request: [String: Any] = ["op": "list", "query": query, "limit": limit]
        request["kind"] = kind
        request["before"] = before
        return try self.request(request)
    }

    func detail(_ id: Int64) throws -> Clip {
        try request(["op": "detail", "id": id])
    }

    func image(_ id: Int64, into url: URL, thumbnail: Bool, maxBytes: Int? = nil) throws -> ClipImage {
        var request: [String: Any] = ["op": thumbnail ? "thumbnail" : "exportImage", "id": id, "path": url.path]
        request["maxBytes"] = maxBytes
        return try self.request(request)
    }

    func save(_ items: [ClipImport], batchID: UUID, epoch: Int64, source: ClipSource, automatic: Bool) throws -> ClipSave {
        let request = SaveRequest(batchId: batchID.uuidString, epoch: epoch, source: source.rawValue,
                                  automatic: automatic, items: items)
        return try run(JSONEncoder().encode(request))
    }

    func delete(_ id: Int64) throws -> ClipboardState {
        try request(["op": "delete", "id": id])
    }

    func clear() throws -> ClipboardState {
        try request(["op": "clear"])
    }

    func settings(keyboard: Bool?, app: Bool?) throws -> ClipboardState {
        var request: [String: Any] = ["op": "settings"]
        request["keyboardCapture"] = keyboard
        request["appCapture"] = app
        return try self.request(request)
    }

    private func request<Value: Decodable>(_ fields: [String: Any]) throws -> Value {
        try run(JSONSerialization.data(withJSONObject: fields))
    }

    private func run<Value: Decodable>(_ data: Data) throws -> Value {
        let path = try databasePath()
        let json = String(decoding: data, as: UTF8.self)
        let response = path.withCString { database in
            json.withCString { clip_core_call(database, readOnly, $0) }
        }
        guard let response else { throw ClipboardFailure.storage }
        defer { clip_core_free(response) }
        let data = Data(bytes: response, count: strlen(response))
        let envelope = try JSONDecoder().decode(Envelope<Value>.self, from: data)
        if let value = envelope.ok { return value }
        throw envelope.error?.localized ?? ClipboardFailure.storage
    }

    private func databasePath() throws -> String {
        let manager = FileManager.default
        guard let group = Bundle.main.object(forInfoDictionaryKey: "ClipHistoryAppGroup") as? String,
              let container = manager.containerURL(forSecurityApplicationGroupIdentifier: group)
        else { throw ClipboardFailure.storage }

        var directory = container.appendingPathComponent("History", isDirectory: true)
        if !readOnly {
            try manager.createDirectory(
                at: directory, withIntermediateDirectories: true,
                attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
            )
            var attributes = URLResourceValues()
            attributes.isExcludedFromBackup = true
            try directory.setResourceValues(attributes)
        }
        return directory.appendingPathComponent("history.sqlite").path
    }
}
