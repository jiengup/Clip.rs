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
        case "invalidRetention": description = "条数和天数必须是正整数。"
        case "emptyCollection": description = "请输入集合名称。"
        case "duplicateCollection": description = "这个集合名称已存在。"
        case "emptySnippet": description = "请输入正文。"
        case "emptyClip": description = "请输入要保存的文字。"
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

struct HistoryRetention: Decodable, Sendable {
    let maxRecords: Int64?
    let maxDays: Int64?
}

struct HistoryUsage: Decodable, Sendable {
    let scope: String
    let count: Int64
    let bytes: Int64
}

struct HistoryManagement: Decodable, Sendable {
    let retention: HistoryRetention
    let stats: [HistoryUsage]
}

struct CloudArchiveState: Decodable, Sendable {
    let device: String
    let generation: Int64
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
    let title: String?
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

struct SnippetSummary: Decodable, Sendable {
    let id: Int64
    let title: String
    let preview: String
    let kind: String
}

struct CollectionStorage: Decodable, Sendable {
    struct Usage: Decodable, Sendable {
        let id: Int64?
        let name: String
        let count: Int64
        let bytes: Int64
    }

    let count: Int64
    let bytes: Int64
    let collections: [Usage]
}

struct SnippetCollection: Decodable, Sendable {
    let id: Int64
    let name: String
    let icon: String
}

struct SnippetCollections: Decodable, Sendable {
    let items: [SnippetCollection]
}

struct Snippet: Decodable, Sendable {
    let id: Int64
    let title: String
    let text: String
    let collectionId: Int64?
    let kind: String
}

struct SnippetPage: Decodable, Sendable {
    let items: [SnippetSummary]
    let nextCursor: Int64?
    let version: Int64
}

struct SnippetChange: Decodable, Sendable {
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
        let deduplicateLatest: Bool
        let items: [ClipImport]
    }

    private let readOnly: Bool

    init(readOnly: Bool = false) {
        self.readOnly = readOnly
    }

    func cloudState() throws -> CloudArchiveState {
        try request(["op": "cloudState"])
    }

    func exportCloud(_ url: URL) throws -> CloudArchiveState {
        try request(["op": "cloudExport", "path": url.path])
    }

    func mergeCloud(_ url: URL) throws -> SnippetChange {
        try request(["op": "cloudMerge", "path": url.path])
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

    func editClip(_ id: Int64, title: String, text: String?) throws -> SnippetChange {
        var fields: [String: Any] = ["op": "editClip", "id": id, "title": title]
        fields["text"] = text
        return try request(fields)
    }

    func addClip(_ id: Int64, to collection: Int64) throws -> SnippetChange {
        try request(["op": "addClipToCollection", "id": id, "collectionId": collection])
    }

    func collectionStorage() throws -> CollectionStorage {
        try request(["op": "collectionStorage"])
    }

    func snippets(before: Int64? = nil, collection: Int64? = nil, query: String = "") throws -> SnippetPage {
        var fields: [String: Any] = ["op": "snippets", "query": query]
        fields["before"] = before
        fields["collectionId"] = collection
        return try request(fields)
    }

    func snippet(_ id: Int64) throws -> Snippet {
        try request(["op": "snippet", "id": id])
    }

    func saveSnippet(id: Int64?, title: String, text: String, collection: Int64?) throws -> SnippetChange {
        var fields: [String: Any] = ["op": "saveSnippet", "title": title, "text": text]
        fields["id"] = id
        fields["collectionId"] = collection
        return try request(fields)
    }

    func deleteSnippet(_ id: Int64) throws -> SnippetChange {
        try request(["op": "deleteSnippet", "id": id])
    }

    func clearSnippets(_ group: [String: Any]) throws -> SnippetChange {
        try request(["op": "clearSnippets", "group": group])
    }

    func collections() throws -> SnippetCollections {
        try request(["op": "collections"])
    }

    func saveCollection(id: Int64?, name: String, icon: String?) throws -> SnippetChange {
        var fields: [String: Any] = ["op": "saveCollection", "name": name]
        fields["id"] = id
        fields["icon"] = icon
        return try request(fields)
    }

    func deleteCollection(_ id: Int64) throws -> SnippetChange {
        try request(["op": "deleteCollection", "id": id])
    }

    func image(_ id: Int64, into url: URL, thumbnail: Bool, snippet: Bool = false, maxBytes: Int? = nil) throws -> ClipImage {
        let operation = snippet ? (thumbnail ? "snippetThumbnail" : "snippetImage") : (thumbnail ? "thumbnail" : "exportImage")
        var request: [String: Any] = ["op": operation, "id": id, "path": url.path]
        request["maxBytes"] = maxBytes
        return try self.request(request)
    }

    func save(
        _ items: [ClipImport], batchID: UUID, epoch: Int64, source: ClipSource, automatic: Bool, deduplicateLatest: Bool
    ) throws -> ClipSave {
        let request = SaveRequest(batchId: batchID.uuidString, epoch: epoch, source: source.rawValue,
                                  automatic: automatic, deduplicateLatest: deduplicateLatest, items: items)
        return try run(JSONEncoder().encode(request))
    }

    func delete(_ id: Int64) throws -> ClipboardState {
        try request(["op": "delete", "id": id])
    }

    func clear() throws -> ClipboardState {
        try request(["op": "clear"])
    }

    func historyManagement() throws -> (HistoryManagement, Int) {
        let management: HistoryManagement = try request(["op": "historyManagement"])
        let path = try databasePath()
        let allocatedBytes = ["", "-wal", "-shm"].reduce(0) { total, suffix in
            let url = URL(fileURLWithPath: path + suffix)
            let resource = try? url.resourceValues(forKeys: [.fileAllocatedSizeKey])
            return total + (resource?.fileAllocatedSize ?? 0)
        }
        return (management, allocatedBytes)
    }

    func setRetention(maxRecords: Int64?, maxDays: Int64?) throws -> ClipboardState {
        var fields: [String: Any] = ["op": "setRetention"]
        fields["maxRecords"] = maxRecords
        fields["maxDays"] = maxDays
        return try request(fields)
    }

    func maintainHistory() throws -> ClipboardState {
        try request(["op": "maintainHistory"])
    }

    func cleanHistory(_ scope: String) throws -> ClipboardState {
        try request(["op": "cleanHistory", "scope": scope])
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

enum ClipboardPermissionEvidence {
    static let pasteKey = "clipboard.lastObservedAutomaticPaste"
    static let keyboardKey = "clipboard.lastObservedKeyboardFullAccess"

    static var sharedDefaults: UserDefaults? {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "ClipHistoryAppGroup") as? String else { return nil }
        return UserDefaults(suiteName: group)
    }
}
