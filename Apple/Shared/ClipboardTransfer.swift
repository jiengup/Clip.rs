import Foundation
import ImageIO
import UIKit
import UniformTypeIdentifiers

enum ClipboardTransfer {
    static let localExportType = "com.cliphistory.local-export"
    static let readableTypes: [UTType] = [.image, .url, .text]
    static let keyboardImageLimit = 8 * 1_024 * 1_024
    static let appImageLimit = 64 * 1_024 * 1_024
    private static let imageTypes: [UTType] = [.png, .jpeg, .heic, .heif]

    static func imageType(in identifiers: [String]) -> String? {
        identifiers.first { identifier in imageTypes.contains { $0.identifier == identifier } }
    }

    static func imageProvider(_ data: Data, type: String) -> NSItemProvider {
        let provider = NSItemProvider()
        provider.registerDataRepresentation(forTypeIdentifier: type, visibility: .all) { complete in
            complete(data, nil)
            return nil
        }
        return provider
    }

    static func decode(
        _ provider: NSItemProvider, ordinal: Int, directory: URL, imageLimit: Int
    ) async throws -> ClipImport {
        let registered = provider.registeredTypeIdentifiers.compactMap { UTType($0) }
        var failure: Error?
        for type in registered where imageTypes.contains(type) {
            do {
                let image = directory.appendingPathComponent("\(ordinal).image")
                do {
                    try await copyRepresentation(provider, type: type, to: image, limit: imageLimit)
                } catch let size as ClipboardFailure where size.code == "tooLarge" {
                    throw size
                } catch {
                    let data = try await loadData(provider, type: type)
                    guard data.count <= imageLimit else { throw ClipboardFailure.tooLarge }
                    try data.write(to: image, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
                }
                return try prepareImage(image, ordinal: ordinal, directory: directory)
            } catch {
                failure = error
                try? FileManager.default.removeItem(at: directory.appendingPathComponent("\(ordinal).image"))
            }
        }
        if failure == nil, provider.canLoadObject(ofClass: UIImage.self) {
            do {
                let image = directory.appendingPathComponent("\(ordinal).image")
                let data = try await loadImage(provider, limit: imageLimit)
                try data.write(to: image, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
                return try prepareImage(image, ordinal: ordinal, directory: directory)
            } catch {
                failure = error
            }
        }
        for type in registered where type.conforms(to: .plainText) || type == .text {
            if let data = try? await loadData(provider, type: type),
               let text = String(data: data, encoding: type == .utf16PlainText ? .utf16 : .utf8) {
                return ClipImport(ordinal: ordinal, text: text)
            }
        }
        if provider.canLoadObject(ofClass: NSString.self) {
            do {
                let text = try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<String, Error>) in
                    _ = provider.loadObject(ofClass: NSString.self) { object, error in
                        if let value = object as? String {
                            continuation.resume(returning: value)
                        } else {
                            continuation.resume(throwing: error ?? ClipboardFailure.unsupported)
                        }
                    }
                }
                return ClipImport(ordinal: ordinal, text: text)
            } catch {
                failure = failure ?? error
            }
        }
        if provider.canLoadObject(ofClass: NSURL.self) {
            do {
                let url = try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<URL, Error>) in
                    _ = provider.loadObject(ofClass: URL.self) { url, error in
                        if let url { continuation.resume(returning: url) }
                        else { continuation.resume(throwing: error ?? ClipboardFailure.unsupported) }
                    }
                }
                return ClipImport(ordinal: ordinal, text: url.absoluteString)
            } catch {
                failure = failure ?? error
            }
        }
        throw failure ?? ClipboardFailure.unsupported
    }

    static func temporaryDirectory() throws -> URL {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(
            at: directory, withIntermediateDirectories: false,
            attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
        )
        return directory
    }

    static func imageData(
        _ id: Int64, store: ClipboardStore, thumbnail: Bool = false, snippet: Bool = false, maxBytes: Int? = nil
    ) async throws -> (Data, ClipImage) {
        let directory = try temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("image")
        let image = try await store.image(id, into: url, thumbnail: thumbnail, snippet: snippet, maxBytes: maxBytes)
        return (try Data(contentsOf: url), image)
    }

    static func preview(_ id: Int64, store: ClipboardStore, thumbnail: Bool, snippet: Bool = false) async throws -> CGImage {
        let directory = try temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("image")
        _ = try await store.image(id, into: url, thumbnail: thumbnail, snippet: snippet)
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let preview = downsample(source, maximumSize: thumbnail ? 256 : 1_600)
        else { throw ClipboardFailure.unsupported }
        return preview
    }

    @MainActor
    @discardableResult
    static func copy(_ clip: Clip, store: ClipboardStore, png: Bool = false, maxBytes: Int? = nil) async throws -> NSItemProvider {
        if let text = clip.text {
            return publishText(text)
        }
        if png {
            let directory = try temporaryDirectory()
            defer { try? FileManager.default.removeItem(at: directory) }
            let url = directory.appendingPathComponent("image")
            _ = try await store.image(clip.id, into: url, thumbnail: false, maxBytes: maxBytes)
            return publishImage(try await encodePNG(url), type: UTType.png.identifier)
        }
        let (data, image) = try await imageData(clip.id, store: store, maxBytes: maxBytes)
        return publishImage(data, type: image.uti)
    }

    @MainActor
    @discardableResult
    static func copy(_ snippet: Snippet, store: ClipboardStore, maxBytes: Int? = nil) async throws -> NSItemProvider {
        if snippet.kind == "image" {
            let (data, image) = try await imageData(snippet.id, store: store, snippet: true, maxBytes: maxBytes)
            return publishImage(data, type: image.uti)
        }
        return publishText(snippet.text)
    }

    @MainActor
    private static func publishText(_ text: String) -> NSItemProvider {
        copyToPasteboard([UTType.utf8PlainText.identifier: text])
        return NSItemProvider(object: text as NSString)
    }

    @MainActor
    private static func publishImage(_ data: Data, type: String) -> NSItemProvider {
        copyToPasteboard([type: data])
        return imageProvider(data, type: type)
    }

    @MainActor
    private static func copyToPasteboard(_ representations: [String: Any]) {
        var item = representations
        // The marker prevents an automatic re-import while preserving the standard representation.
        item[localExportType] = Data([1])
        UIPasteboard.general.setItems([item], options: [.localOnly: true])
    }

    private static func loadData(_ provider: NSItemProvider, type: UTType) async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            _ = provider.loadDataRepresentation(for: type) { data, error in
                if let data { continuation.resume(returning: data) }
                else { continuation.resume(throwing: error ?? ClipboardFailure.unsupported) }
            }
        }
    }

    private static func copyRepresentation(_ provider: NSItemProvider, type: UTType, to destination: URL, limit: Int) async throws {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            _ = provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, error in
                do {
                    guard let url else { throw error ?? ClipboardFailure.unsupported }
                    let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize
                    guard let size, size <= limit else { throw ClipboardFailure.tooLarge }
                    try FileManager.default.copyItem(at: url, to: destination)
                    try FileManager.default.setAttributes(
                        [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
                        ofItemAtPath: destination.path
                    )
                    continuation.resume()
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private static func loadImage(_ provider: NSItemProvider, limit: Int) async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            _ = provider.loadObject(ofClass: UIImage.self) { object, error in
                guard let image = object as? UIImage, let data = image.pngData() else {
                    return continuation.resume(throwing: error ?? ClipboardFailure.unsupported)
                }
                guard data.count <= limit else {
                    return continuation.resume(throwing: ClipboardFailure.tooLarge)
                }
                continuation.resume(returning: data)
            }
        }
    }

    private static func prepareImage(_ url: URL, ordinal: Int, directory: URL) throws -> ClipImport {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let identifier = CGImageSourceGetType(source) as String?,
              let type = UTType(identifier), imageTypes.contains(type),
              let metadata = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = metadata[kCGImagePropertyPixelWidth] as? Int,
              let height = metadata[kCGImagePropertyPixelHeight] as? Int,
              width > 0, height > 0, width <= 30_000, height <= 30_000,
              let preview = downsample(source, maximumSize: 180)
        else { throw ClipboardFailure.unsupported }

        let thumbnail = directory.appendingPathComponent("\(ordinal).jpg")
        guard let destination = CGImageDestinationCreateWithURL(thumbnail as CFURL, UTType.jpeg.identifier as CFString, 1, nil)
        else { throw ClipboardFailure.storage }
        CGImageDestinationAddImage(destination, preview, nil)
        guard CGImageDestinationFinalize(destination) else { throw ClipboardFailure.storage }
        return ClipImport(ordinal: ordinal, image: url, thumbnail: thumbnail, uti: type.identifier, width: width, height: height)
    }

    private static func downsample(_ source: CGImageSource, maximumSize: Int) -> CGImage? {
        CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maximumSize
        ] as CFDictionary)
    }

    private static func encodePNG(_ url: URL) async throws -> Data {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let metadata = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = metadata[kCGImagePropertyPixelWidth] as? Int,
              let height = metadata[kCGImagePropertyPixelHeight] as? Int,
              width * height <= 30_000_000,
              let image = downsample(source, maximumSize: max(width, height))
        else { throw ClipboardFailure.tooLarge }
        let buffer = NSMutableData()
        guard let writer = CGImageDestinationCreateWithData(buffer, UTType.png.identifier as CFString, 1, nil)
        else { throw ClipboardFailure.storage }
        CGImageDestinationAddImage(writer, image, nil)
        guard CGImageDestinationFinalize(writer) else { throw ClipboardFailure.storage }
        return buffer as Data
    }
}

@MainActor
final class PasteReceiver: UIView {
    private let control: UIPasteControl
    private let onPaste: ([NSItemProvider]) -> Void

    init(compact: Bool = false, round: Bool = false, onPaste: @escaping ([NSItemProvider]) -> Void) {
        let configuration = UIPasteControl.Configuration()
        configuration.displayMode = compact ? .iconOnly : .iconAndLabel
        if compact {
            configuration.baseBackgroundColor = .tertiarySystemFill
            configuration.baseForegroundColor = .label
        }
        if round {
            configuration.cornerStyle = .capsule
            configuration.baseBackgroundColor = .secondarySystemGroupedBackground
        }
        control = UIPasteControl(configuration: configuration)
        self.onPaste = onPaste
        super.init(frame: .zero)
        pasteConfiguration = UIPasteConfiguration(acceptableTypeIdentifiers: ClipboardTransfer.readableTypes.map(\.identifier))
        control.target = self
        control.accessibilityLabel = "粘贴并收录"
        control.translatesAutoresizingMaskIntoConstraints = false
        addSubview(control)
        NSLayoutConstraint.activate([
            control.topAnchor.constraint(equalTo: topAnchor),
            control.leadingAnchor.constraint(equalTo: leadingAnchor),
            control.trailingAnchor.constraint(equalTo: trailingAnchor),
            control.bottomAnchor.constraint(equalTo: bottomAnchor)
        ])
    }

    required init?(coder: NSCoder) { nil }

    override func paste(itemProviders: [NSItemProvider]) {
        onPaste(itemProviders)
    }
}
