import UIKit

struct CaptureResult {
    let saved: Int
    let failed: Int
    let version: Int64?
    let message: String?

    var status: String {
        if failed == 0 {
            return saved > 0 ? "已保存 \(saved) 项。" : "没有新增条目。"
        }
        let reason = message.map { " \($0)" } ?? ""
        if saved > 0 { return "已保存 \(saved) 项，\(failed) 项未保存。\(reason)" }
        return "\(failed) 项未保存。\(reason)"
    }
}

@MainActor
final class CaptureBatch {
    private let store: ClipboardStore
    private let source: ClipSource
    private let automatic: Bool
    private let deduplicateLatest: Bool
    private let id = UUID()
    private let imageLimit: Int
    private let providers: [NSItemProvider]
    private var pending: [Int]
    private var epoch: Int64?
    private var savedCount = 0

    init(
        _ providers: [NSItemProvider], store: ClipboardStore, source: ClipSource, automatic: Bool,
        epoch: Int64? = nil, deduplicateLatest: Bool = false
    ) {
        self.providers = providers
        self.store = store
        self.source = source
        self.automatic = automatic
        self.deduplicateLatest = deduplicateLatest
        self.imageLimit = source == .keyboard ? ClipboardTransfer.keyboardImageLimit : ClipboardTransfer.appImageLimit
        self.pending = Array(providers.indices)
        self.epoch = epoch
    }

    func run() async -> CaptureResult {
        guard !pending.isEmpty else {
            return CaptureResult(saved: savedCount, failed: 0, version: nil, message: nil)
        }

        do {
            if epoch == nil { epoch = try await store.state().epoch }
            guard let epoch else { throw ClipboardFailure.storage }
            let directory = try ClipboardTransfer.temporaryDirectory()
            defer { try? FileManager.default.removeItem(at: directory) }

            var decoded: [ClipImport] = []
            var message: String?
            for ordinal in pending {
                try Task.checkCancellation()
                do {
                    let item = try await ClipboardTransfer.decode(
                        providers[ordinal], ordinal: ordinal, directory: directory, imageLimit: imageLimit
                    )
                    decoded.append(item)
                } catch {
                    message = message ?? (error as? ClipboardFailure)?.message ?? "部分来源内容暂时无法读取。"
                }
            }

            guard !decoded.isEmpty else {
                return CaptureResult(saved: savedCount, failed: pending.count, version: nil, message: message)
            }
            try Task.checkCancellation()
            let result = try await store.save(
                decoded, batchID: id, epoch: epoch, source: source, automatic: automatic, deduplicateLatest: deduplicateLatest
            )
            let savedOrdinals = Set(decoded.map(\.ordinal))
            pending.removeAll { savedOrdinals.contains($0) }
            savedCount += result.saved
            return CaptureResult(saved: savedCount, failed: pending.count, version: result.version, message: message)
        } catch {
            let message = (error as? ClipboardFailure)?.message ?? "保存未完成，请稍后重试。"
            return CaptureResult(saved: savedCount, failed: pending.count, version: nil, message: message)
        }
    }
}

@MainActor
final class ClipboardCapture {
    private static let pasteUnavailable = ClipboardFailure(
        code: "pasteUnavailable",
        message: "自动读取未获准。请在系统设置的 Clip History 中允许「从其他 App 粘贴」，或点「粘贴」保存。"
    )

    struct Attempt {
        let revision: Int
        let providers: [NSItemProvider]
    }

    private var attemptedRevision: Int?
    private var committedRevision: Int?

    func reset() {
        attemptedRevision = nil
        committedRevision = nil
    }

    func beginPresentation() {
        attemptedRevision = nil
    }

    func currentAttempt(from pasteboard: UIPasteboard = .general) throws -> Attempt? {
        let revision = pasteboard.changeCount
        guard attemptedRevision != revision, committedRevision != revision else { return nil }
        attemptedRevision = revision
        let types = pasteboard.types
        guard !types.contains(ClipboardTransfer.localExportType) else { return nil }
        let providers: [NSItemProvider]
        if pasteboard.numberOfItems == 1, pasteboard.hasImages,
           let type = ClipboardTransfer.imageType(in: types) {
            guard let data = pasteboard.data(forPasteboardType: type) else { throw Self.pasteUnavailable }
            providers = [ClipboardTransfer.imageProvider(data, type: type)]
        } else if pasteboard.numberOfItems == 1, pasteboard.hasStrings, !pasteboard.hasImages {
            // Read through UIKit while this UI is active so iOS can resolve paste access.
            guard let text = pasteboard.string else { throw Self.pasteUnavailable }
            providers = [NSItemProvider(object: text as NSString)]
        } else {
            providers = pasteboard.itemProviders
        }
        guard revision == pasteboard.changeCount else {
            attemptedRevision = nil
            return nil
        }
        return providers.isEmpty ? nil : Attempt(revision: revision, providers: providers)
    }

    func markCommitted(_ revision: Int) {
        committedRevision = revision
    }
}
