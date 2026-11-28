import UIKit
import UniformTypeIdentifiers

@main
struct ClipboardTransferProbe {
    static func main() async throws {
        try await verify(contents: "剪贴板 🌱", type: .utf8PlainText, advertiseBrokenImage: false)
        try await verify(contents: "保留仍可读取的文本", type: .plainText, advertiseBrokenImage: true)
        try await verifyAutomaticTextSnapshot()
        try await verifyAutomaticImageSnapshot()
        verifyRelativeTime()
        print("5 clipboard regression checks passed")
    }

    private static func verifyRelativeTime() {
        let cases: [(TimeInterval, String)] = [
            (59, "59 秒前"), (60, "1 分钟前"), (3_600, "1 小时前"),
            (86_400, "1 天前"), (2_592_000, "不到 1 年前"), (31_536_000, "1 年前")
        ]
        for (elapsed, expected) in cases {
            precondition(RelativeImportTime.label(savedAt: 100, now: 100 + elapsed) == expected)
        }
    }

    @MainActor
    private static func verifyAutomaticTextSnapshot() async throws {
        let pasteboard = UIPasteboard.withUniqueName()
        defer { UIPasteboard.remove(withName: pasteboard.name) }
        pasteboard.string = "Safari 选中文字"
        let capture = ClipboardCapture()
        let attempt = try capture.currentAttempt(from: pasteboard)
        let provider = try require(attempt?.providers.first)
        let directory = try ClipboardTransfer.temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let clip = try await ClipboardTransfer.decode(provider, ordinal: 0, directory: directory, imageLimit: 1_000)
        precondition(clip.text == "Safari 选中文字")
        let duplicate = try capture.currentAttempt(from: pasteboard)
        precondition(duplicate == nil)
    }

    @MainActor
    private static func verifyAutomaticImageSnapshot() async throws {
        let pasteboard = UIPasteboard.withUniqueName()
        defer { UIPasteboard.remove(withName: pasteboard.name) }
        let png = UIGraphicsImageRenderer(size: CGSize(width: 3, height: 2)).pngData { context in
            UIColor.systemBlue.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 3, height: 2))
        }
        pasteboard.setItems([[UTType.png.identifier: png]])
        let capture = ClipboardCapture()
        let attempt = try require(capture.currentAttempt(from: pasteboard))
        let provider = try require(attempt.providers.first)
        let directory = try ClipboardTransfer.temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let clip = try await ClipboardTransfer.decode(provider, ordinal: 0, directory: directory, imageLimit: 10_000)
        let path = try require(clip.path)
        let storedPNG = try Data(contentsOf: URL(fileURLWithPath: path))
        precondition(clip.kind == "image" && clip.uti == UTType.png.identifier && storedPNG == png)
    }

    private static func require<T>(_ value: T?) throws -> T {
        guard let value else { throw ClipboardFailure.unsupported }
        return value
    }

    private static func verify(contents: String, type: UTType, advertiseBrokenImage: Bool) async throws {
        let provider = NSItemProvider()
        if advertiseBrokenImage {
            provider.registerDataRepresentation(forTypeIdentifier: UTType.png.identifier, visibility: .all) { complete in
                complete(nil, NSError(domain: NSItemProvider.errorDomain, code: -1000))
                return nil
            }
        }
        provider.registerDataRepresentation(forTypeIdentifier: type.identifier, visibility: .all) { complete in
            complete(Data(contents.utf8), nil)
            return nil
        }

        let directory = try ClipboardTransfer.temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let clip = try await ClipboardTransfer.decode(provider, ordinal: 0, directory: directory, imageLimit: 1_000)
        precondition(clip.text == contents)
    }
}
