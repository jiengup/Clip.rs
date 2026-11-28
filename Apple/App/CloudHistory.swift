import Foundation
import CryptoKit

private enum CloudFailure: LocalizedError {
    case unavailable, accountChanged, conflict, upload, download

    var errorDescription: String? {
        switch self {
        case .unavailable: return "iCloud Drive 不可用。请确认已登录并开启 iCloud Drive。"
        case .accountChanged: return "iCloud 账户已更改。请关闭同步，再为新账户开启。"
        case .conflict: return "iCloud 中的同步文件发生冲突。"
        case .upload: return "iCloud 上传失败，稍后会重试。"
        case .download: return "iCloud 下载失败，稍后会重试。"
        }
    }
}

private struct CloudResult: Sendable {
    let confirmed: Bool
    let historyVersion: Int64?
}

// All container lookups and coordinated file transfers happen outside the UI actor.
private actor CloudDrive {
    static let fileExtension = "cliphistory"
    static let enabledKey = "cloudHistory.enabled"
    static let accountKey = "cloudHistory.account"
    private let store: ClipboardStore
    private var publishedGeneration: Int64?
    private var importedDates: [URL: Date] = [:]

    init(store: ClipboardStore) {
        self.store = store
    }

    func reset() {
        publishedGeneration = nil
        importedDates.removeAll()
    }

    func sync(containerID: String, discovered: [URL], gathering: Bool) async throws -> CloudResult {
        guard let account = Self.account(),
              let container = FileManager.default.url(forUbiquityContainerIdentifier: containerID)
        else { throw CloudFailure.unavailable }
        let preferences = UserDefaults.standard
        if let previous = preferences.data(forKey: Self.accountKey), previous != account {
            throw CloudFailure.accountChanged
        }
        try Task.checkCancellation()
        guard preferences.bool(forKey: Self.enabledKey) else { throw CancellationError() }
        preferences.set(account, forKey: Self.accountKey)

        let documents = container.appendingPathComponent("Documents", isDirectory: true)
        try FileManager.default.createDirectory(at: documents, withIntermediateDirectories: true)
        let local = try await store.cloudState()
        let own = documents.appendingPathComponent("replica-\(local.device).\(Self.fileExtension)")
        var waiting = gathering
        var historyVersion: Int64?

        for remote in discovered where Self.isReplica(remote) && remote.lastPathComponent != own.lastPathComponent {
            try validate(account)
            let values = try remote.resourceValues(forKeys: [
                .ubiquitousItemDownloadingStatusKey, .ubiquitousItemDownloadingErrorKey,
                .ubiquitousItemHasUnresolvedConflictsKey, .contentModificationDateKey
            ])
            if values.ubiquitousItemHasUnresolvedConflicts == true { throw CloudFailure.conflict }
            if values.ubiquitousItemDownloadingError != nil { throw CloudFailure.download }
            guard values.ubiquitousItemDownloadingStatus == .current else {
                try FileManager.default.startDownloadingUbiquitousItem(at: remote)
                waiting = true
                continue
            }
            if let modified = values.contentModificationDate, importedDates[remote] == modified { continue }
            let staging = try ClipboardTransfer.temporaryDirectory()
            defer { try? FileManager.default.removeItem(at: staging) }
            let snapshot = staging.appendingPathComponent("incoming.sqlite")
            try Self.read(remote, into: snapshot)
            try validate(account)
            historyVersion = try await store.mergeCloud(snapshot).version
            importedDates[remote] = values.contentModificationDate
        }

        if publishedGeneration != local.generation || !FileManager.default.fileExists(atPath: own.path) {
            let staging = try ClipboardTransfer.temporaryDirectory()
            defer { try? FileManager.default.removeItem(at: staging) }
            let snapshot = staging.appendingPathComponent("outgoing.sqlite")
            let exported = try await store.exportCloud(snapshot)
            try validate(account)
            try Self.publish(snapshot, to: own)
            publishedGeneration = exported.generation
            // Confirm the new version on a later turn, after coordination has completed.
            return CloudResult(confirmed: false, historyVersion: historyVersion)
        }
        try validate(account)
        let upload = try own.resourceValues(forKeys: [
            .ubiquitousItemIsUploadedKey, .ubiquitousItemIsUploadingKey,
            .ubiquitousItemUploadingErrorKey, .ubiquitousItemHasUnresolvedConflictsKey
        ])
        if upload.ubiquitousItemHasUnresolvedConflicts == true { throw CloudFailure.conflict }
        if upload.ubiquitousItemUploadingError != nil { throw CloudFailure.upload }
        return CloudResult(
            confirmed: !waiting && upload.ubiquitousItemIsUploaded == true && upload.ubiquitousItemIsUploading != true,
            historyVersion: historyVersion
        )
    }

    private func validate(_ account: Data) throws {
        try Task.checkCancellation()
        guard UserDefaults.standard.bool(forKey: Self.enabledKey) else { throw CancellationError() }
        guard Self.account() == account else { throw CloudFailure.accountChanged }
    }

    private static func account() -> Data? {
        guard let token = FileManager.default.ubiquityIdentityToken,
              let encoded = try? NSKeyedArchiver.archivedData(withRootObject: token, requiringSecureCoding: false)
        else { return nil }
        return Data(SHA256.hash(data: encoded))
    }

    private static func isReplica(_ url: URL) -> Bool {
        let name = url.deletingPathExtension().lastPathComponent
        let key = name.dropFirst("replica-".count)
        return url.pathExtension == fileExtension && name.hasPrefix("replica-") && key.count == 32
            && key.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }

    private static func read(_ url: URL, into destination: URL) throws {
        var coordination: NSError?
        var failure: Error?
        NSFileCoordinator().coordinate(readingItemAt: url, options: [], error: &coordination) { coordinated in
            do { try FileManager.default.copyItem(at: coordinated, to: destination) }
            catch { failure = error }
        }
        if let error = coordination ?? failure { throw error }
    }

    private static func publish(_ snapshot: URL, to url: URL) throws {
        var coordination: NSError?
        var failure: Error?
        NSFileCoordinator().coordinate(writingItemAt: url, options: .forReplacing, error: &coordination) { coordinated in
            do {
                let manager = FileManager.default
                if manager.fileExists(atPath: coordinated.path) {
                    let values = try coordinated.resourceValues(forKeys: [
                        .ubiquitousItemDownloadingStatusKey, .ubiquitousItemHasUnresolvedConflictsKey
                    ])
                    if values.ubiquitousItemHasUnresolvedConflicts == true { throw CloudFailure.conflict }
                    if let status = values.ubiquitousItemDownloadingStatus, status != .current {
                        try manager.startDownloadingUbiquitousItem(at: coordinated)
                        throw CloudFailure.download
                    }
                    _ = try manager.replaceItemAt(coordinated, withItemAt: snapshot)
                } else {
                    try manager.moveItem(at: snapshot, to: coordinated)
                }
            } catch {
                failure = error
            }
        }
        if let error = coordination ?? failure { throw error }
    }
}

@MainActor
final class CloudHistory {
    private let drive: CloudDrive
    private let containerID: String?
    private let query = NSMetadataQuery()
    private var task: Task<Void, Never>?
    private var active = false
    private var phase = "off"
    private var message = "仅存储在此设备。"
    var onStatus: (([String: Any]) -> Void)?
    var onHistoryChanged: ((Int64) -> Void)?

    init(store: ClipboardStore) {
        drive = CloudDrive(store: store)
        containerID = Bundle.main.object(forInfoDictionaryKey: "ClipHistoryCloudContainer") as? String
        query.searchScopes = [NSMetadataQueryUbiquitousDocumentsScope]
        query.predicate = NSPredicate(format: "%K ENDSWITH %@", NSMetadataItemFSNameKey, ".\(CloudDrive.fileExtension)")
        if enabled {
            phase = "syncing"
            message = "正在等待 iCloud 同步…"
        }
    }

    private var enabled: Bool { UserDefaults.standard.bool(forKey: CloudDrive.enabledKey) }

    func snapshot() -> [String: Any] {
        ["enabled": enabled, "phase": phase, "message": message]
    }

    func setEnabled(_ enabled: Bool) -> [String: Any] {
        let preferences = UserDefaults.standard
        preferences.set(enabled, forKey: CloudDrive.enabledKey)
        if enabled {
            update("syncing", "正在等待 iCloud 同步…")
            start()
        } else {
            stop()
            preferences.removeObject(forKey: CloudDrive.accountKey)
            Task { await drive.reset() }
            update("off", "仅存储在此设备。")
        }
        return snapshot()
    }

    func setActive(_ active: Bool) {
        self.active = active
        if active { start() } else { stop() }
    }

    private func start() {
        guard enabled, active, task == nil else { return }
        guard let containerID else {
            update("failed", "此构建未配置 iCloud Drive 容器。")
            return
        }
        guard query.start() else {
            update("failed", "暂时无法读取 iCloud Drive 的文件列表。")
            return
        }
        task = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                let files = self.query.results.compactMap {
                    ($0 as? NSMetadataItem)?.value(forAttribute: NSMetadataItemURLKey) as? URL
                }
                do {
                    let result = try await self.drive.sync(
                        containerID: containerID, discovered: files, gathering: self.query.isGathering
                    )
                    guard !Task.isCancelled else { return }
                    if let version = result.historyVersion { self.onHistoryChanged?(version) }
                    if result.confirmed {
                        self.update("synced", "已同步到 iCloud。")
                    } else {
                        self.update("syncing", "正在同步，等待 iCloud 确认…")
                    }
                } catch is CancellationError {
                    return
                } catch {
                    guard !Task.isCancelled else { return }
                    self.update("failed", (error as? LocalizedError)?.errorDescription ?? "暂时无法同步，稍后会重试。")
                }
                try? await Task.sleep(for: .seconds(5))
            }
        }
    }

    private func stop() {
        task?.cancel()
        task = nil
        query.stop()
    }

    private func update(_ phase: String, _ message: String) {
        guard self.phase != phase || self.message != message else { return }
        self.phase = phase
        self.message = message
        onStatus?(snapshot())
    }
}
