import NativeShell
import UIKit

final class ClipboardHostViewController: UIViewController {
    private let shell = NshAppView()
    private let store = ClipboardStore()
    private lazy var cloud = CloudHistory(store: store)
    private let capture = ClipboardCapture()
    private var isActive = false
    private var captureEpoch: Int64 = 0
    private var clipboardMonitor: Task<Void, Never>?
    private var isSaving = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        shell.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(shell)
        NSLayoutConstraint.activate([
            shell.topAnchor.constraint(equalTo: view.topAnchor),
            shell.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            shell.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            shell.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])

        shell.register(component: "ClipboardPasteButton") { [weak self] _ in
            ClipboardPasteComponent { [weak self] providers in
                self?.save(providers)
            }
        }
        let store = self.store
        shell.register(component: "ClipboardImage") { _ in ClipboardImageComponent(store: store) }
        shell.register(component: "CollectionIcon") { _ in CollectionIconComponent() }
        shell.params = ["nativeUI": true]
        shell.register(component: "NativeMenuButton", NativeMenuButton.init)
        shell.register(component: "NativeSegments", NativeSegments.init)
        shell.register(component: "NativeTabBar", NativeTabBar.init)
        shell.register(component: "NativeSwitch", NativeSwitch.init)
        shell.register(component: "NativeSelectableText", NativeSelectableText.init)
        shell.register(component: "NativeHistoryList") { NativeHistoryList($0, store: store) }
        cloud.onStatus = { [weak self] status in self?.shell.send("cloud.changed", status) }
        cloud.onHistoryChanged = { [weak self] version in self?.historyChanged(version) }
        configureBridge()

        guard let url = Bundle.main.url(forResource: "bundle", withExtension: "nshc", subdirectory: "nsh")
            ?? Bundle.main.url(forResource: "bundle", withExtension: "js", subdirectory: "nsh")
        else {
            showLaunchFailure()
            return
        }
        do {
            try shell.loadBundle(at: url)
        } catch {
            showLaunchFailure()
        }
    }

    func becameActive() {
        isActive = true
        cloud.setActive(true)
        shell.send("app.active", [:])
        Task {
            guard let state = try? await store.maintainHistory() else { return }
            historyChanged(state.version)
            updateClipboardMonitor(state)
        }
    }

    func becameInactive() {
        isActive = false
        clipboardMonitor?.cancel()
        clipboardMonitor = nil
        cloud.setActive(false)
    }

    func enteredBackground() {
        capture.beginPresentation()
    }

    private func updateClipboardMonitor(_ state: ClipboardState) {
        captureEpoch = state.epoch
        guard isActive, state.appCapture else {
            clipboardMonitor?.cancel()
            clipboardMonitor = nil
            return
        }
        guard clipboardMonitor == nil else { return }
        // Other processes can write while this scene stays active. A stable
        // change count avoids reopening the clipboard payload on each check.
        clipboardMonitor = Task { [weak self] in
            while !Task.isCancelled {
                self?.captureCurrentClipboard()
                try? await Task.sleep(for: .milliseconds(400))
            }
        }
    }

    private func captureCurrentClipboard() {
        guard !isSaving else { return }
        do {
            guard let attempt = try capture.currentAttempt() else { return }
            save(attempt.providers, revision: attempt.revision, epoch: captureEpoch)
        } catch {
            if (error as? ClipboardFailure)?.code == "pasteUnavailable" {
                observedPasteAccess(false)
            }
            status(error.localizedDescription, error: true)
        }
    }

    private func configureBridge() {
        handle("history.list") { host, args in
            let filter = args["filter"] as? String
            let kind = filter == "text" || filter == "image" ? filter : nil
            let page = try await host.store.list(
                kind: kind,
                query: args["query"] as? String ?? "",
                before: (args["beforeID"] as? String).flatMap(Int64.init),
                limit: min(max(args["limit"] as? Int ?? 30, 1), 100)
            )
            var response: [String: Any] = ["items": page.items.map(host.clippedFields), "version": page.version]
            if let next = page.nextCursor { response["nextBeforeID"] = String(next) }
            return response
        }
        handle("history.detail") { host, args in
            let clip = try await host.store.detail(host.clipID(args))
            var response = host.clippedFields(clip)
            response["text"] = clip.text
            response["width"] = clip.width
            response["height"] = clip.height
            return response
        }
        handle("history.copy") { host, args in
            let clip = try await host.store.detail(host.clipID(args))
            let provider = try await ClipboardTransfer.copy(clip, store: host.store, png: args["format"] as? String == "png")
            try await host.recordCopy(provider)
            return ["copied": true]
        }
        handle("history.edit") { host, args in
            let result = try await host.store.editClip(
                host.clipID(args), title: args["title"] as? String ?? "", text: args["text"] as? String
            )
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("history.addToCollection") { host, args in
            guard let value = args["collectionId"] as? String, let collection = Int64(value) else {
                throw ClipboardFailure(code: "invalidID", message: "无法读取该集合。")
            }
            let result = try await host.store.addClip(host.clipID(args), to: collection)
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("history.delete") { host, args in
            let state = try await host.store.delete(host.clipID(args))
            host.historyChanged(state.version)
            return ["version": state.version]
        }
        handle("history.clear") { host, _ in
            let state = try await host.store.clear()
            host.captureEpoch = state.epoch
            host.capture.markCommitted(UIPasteboard.general.changeCount)
            host.historyChanged(state.version)
            return ["version": state.version]
        }
        handle("history.management") { host, _ in
            let (management, allocatedBytes) = try await host.store.historyManagement()
            var retention: [String: Int64] = [:]
            retention["maxRecords"] = management.retention.maxRecords
            retention["maxDays"] = management.retention.maxDays
            return [
                "retention": retention,
                "stats": management.stats.map { ["scope": $0.scope, "count": $0.count, "bytes": $0.bytes] },
                "allocatedBytes": allocatedBytes
            ]
        }
        handle("history.retention") { host, args in
            let result = try await host.store.setRetention(
                maxRecords: args["maxRecords"] as? Int64, maxDays: args["maxDays"] as? Int64
            )
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("history.clean") { host, args in
            let result = try await host.store.cleanHistory(args["scope"] as? String ?? "")
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("snippets.list") { host, args in
            let before = (args["before"] as? String).flatMap(Int64.init)
            let collection = (args["collectionId"] as? String).flatMap(Int64.init)
            let page = try await host.store.snippets(before: before, collection: collection, query: args["query"] as? String ?? "")
            var response: [String: Any] = [
                "items": page.items.map { ["id": String($0.id), "title": $0.title, "preview": $0.preview, "kind": $0.kind] }
            ]
            if let cursor = page.nextCursor { response["next"] = String(cursor) }
            return response
        }
        handle("snippets.detail") { host, args in
            let snippet = try await host.store.snippet(host.clipID(args))
            var response = ["id": String(snippet.id), "title": snippet.title, "text": snippet.text, "kind": snippet.kind]
            if let id = snippet.collectionId { response["collectionId"] = String(id) }
            return response
        }
        handle("snippets.copy") { host, args in
            let snippet = try await host.store.snippet(host.clipID(args))
            let provider = try await ClipboardTransfer.copy(snippet, store: host.store)
            try await host.recordCopy(provider)
            return ["copied": true]
        }
        handle("snippets.save") { host, args in
            let id = (args["id"] as? String).flatMap(Int64.init)
            let result = try await host.store.saveSnippet(
                id: id, title: args["title"] as? String ?? "", text: args["text"] as? String ?? "",
                collection: (args["collectionId"] as? String).flatMap(Int64.init)
            )
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("snippets.delete") { host, args in
            let result = try await host.store.deleteSnippet(host.clipID(args))
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("collections.list") { host, _ in
            let collections = try await host.store.collections()
            return ["items": collections.items.map { ["id": String($0.id), "name": $0.name, "icon": $0.icon] }]
        }
        handle("collections.storage") { host, _ in
            let storage = try await host.store.collectionStorage()
            return [
                "count": storage.count,
                "bytes": storage.bytes,
                "collections": storage.collections.map { usage in
                    [
                        "id": usage.id.map(String.init) ?? "ungrouped",
                        "name": usage.name,
                        "count": usage.count,
                        "bytes": usage.bytes
                    ] as [String: Any]
                }
            ]
        }
        handle("collections.symbols") { _, _ in
            ["names": CollectionSymbolCatalog.available]
        }
        handle("collections.save") { host, args in
            let id = (args["id"] as? String).flatMap(Int64.init)
            let icon = (args["icon"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            if let icon, UIImage(systemName: icon) == nil,
               !(icon.count == 1 && icon.unicodeScalars.contains(where: {
                   $0.properties.isEmojiPresentation || $0.value == 0xFE0F || $0.value == 0x20E3
               })) {
                throw ClipboardFailure(code: "invalidIcon", message: "请选择预设图标，或输入一个 emoji。")
            }
            let result = try await host.store.saveCollection(id: id, name: args["name"] as? String ?? "", icon: icon)
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("collections.delete") { host, args in
            let result = try await host.store.deleteCollection(host.clipID(args))
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("collections.clear") { host, args in
            guard let group = args["group"] as? String else {
                throw ClipboardFailure(code: "invalidID", message: "无法读取要清空的范围。")
            }
            let scope: [String: Any]
            switch group {
            case "all", "ungrouped": scope = ["kind": group]
            default: scope = ["kind": "collection", "id": try host.clipID(["id": group])]
            }
            let result = try await host.store.clearSnippets(scope)
            host.historyChanged(result.version)
            return ["version": result.version]
        }
        handle("cloud.read") { host, _ in
            host.cloud.snapshot()
        }
        handle("cloud.update") { host, args in
            host.cloud.setEnabled(args["enabled"] as? Bool ?? false)
        }
        handle("settings.read") { host, _ in
            host.settingsFields(try await host.store.state())
        }
        handle("settings.update") { host, args in
            let appCapture = args["appAutoCapture"] as? Bool
            let state = try await host.store.settings(keyboard: args["keyboardAutoCapture"] as? Bool, app: appCapture)
            if appCapture == true { host.capture.beginPresentation() }
            host.updateClipboardMonitor(state)
            return host.settingsFields(state)
        }
        handle("app.openSettings") { _, _ in
            try await Self.openAppSettings()
        }
        handle("permissions.open") { _, _ in
            let result = try await Self.openAppSettings()
            ClipboardPermissionEvidence.sharedDefaults?.removeObject(forKey: ClipboardPermissionEvidence.keyboardKey)
            ClipboardPermissionEvidence.sharedDefaults?.removeObject(forKey: ClipboardPermissionEvidence.pasteKey)
            return result
        }
        handle("permissions.read") { _, _ in
            let defaults = ClipboardPermissionEvidence.sharedDefaults
            func verified(_ key: String) -> Any {
                guard defaults?.bool(forKey: key) == true else { return NSNull() }
                return true
            }
            return [
                "keyboardFullAccess": verified(ClipboardPermissionEvidence.keyboardKey),
                "pasteFromOtherApps": verified(ClipboardPermissionEvidence.pasteKey)
            ]
        }
    }

    private static func openAppSettings() async throws -> [String: Any] {
        guard let url = URL(string: UIApplication.openSettingsURLString), await UIApplication.shared.open(url) else {
            throw ClipboardFailure(code: "settings", message: "请在系统设置中打开 Clip History。")
        }
        return ["opened": true]
    }

    private func observedPasteAccess(_ succeeded: Bool) {
        guard isActive else { return }
        let defaults = ClipboardPermissionEvidence.sharedDefaults
        if succeeded {
            defaults?.set(true, forKey: ClipboardPermissionEvidence.pasteKey)
        } else {
            // A failed pasteboard read does not reveal the user's Settings choice.
            defaults?.removeObject(forKey: ClipboardPermissionEvidence.pasteKey)
        }
        shell.send("permissions.changed", [:])
    }

    private func recordCopy(_ provider: NSItemProvider) async throws {
        let result = await CaptureBatch([provider], store: store, source: .app, automatic: false).run()
        if let version = result.version { historyChanged(version) }
        if result.failed > 0 {
            throw ClipboardFailure(code: "copyNotRecorded", message: "已复制，历史收录失败。\(result.message ?? "")")
        }
    }

    private func handle(
        _ name: String,
        operation: @escaping @MainActor (ClipboardHostViewController, [String: Any]) async throws -> [String: Any]
    ) {
        shell.handle(name) { [weak self] data, reply in
            guard let self else { return reply.reject("Clip History 已关闭。") }
            Task {
                do {
                    reply.resolve(try await operation(self, data as? [String: Any] ?? [:]))
                } catch {
                    let failure = error as? ClipboardFailure ?? .storage
                    reply.resolve(["error": ["code": failure.code, "message": failure.message]])
                }
            }
        }
    }

    private func save(_ providers: [NSItemProvider], revision: Int? = nil, epoch: Int64? = nil) {
        let automatic = revision != nil
        guard !isSaving else {
            if !automatic { status("正在保存上一批内容，请稍后再试。", error: false) }
            return
        }
        guard !providers.isEmpty else {
            if !automatic { status("剪贴板没有可保存的文字或图片。", error: false) }
            return
        }

        isSaving = true
        let batch = CaptureBatch(
            providers, store: store, source: .app, automatic: automatic, epoch: epoch, deduplicateLatest: !automatic
        )
        if !automatic { status("正在保存…", error: false) }
        Task {
            let result = await batch.run()
            isSaving = false
            if let revision, result.failed == 0 {
                capture.markCommitted(revision)
                if result.version != nil { observedPasteAccess(true) }
            }
            if let version = result.version { historyChanged(version) }
            if !automatic || result.saved > 0 || result.failed > 0 {
                status(result.status, error: result.failed > 0)
            }
        }
    }

    private func clipID(_ args: [String: Any]) throws -> Int64 {
        guard let value = args["id"] as? String, let id = Int64(value) else {
            throw ClipboardFailure(code: "invalidID", message: "无法读取该条目。")
        }
        return id
    }

    private func clippedFields(_ clip: Clip) -> [String: Any] {
        var fields: [String: Any] = [
            "id": String(clip.id), "kind": clip.kind, "preview": clip.preview, "savedAt": clip.savedAt * 1_000
        ]
        fields["title"] = clip.title
        return fields
    }

    private func settingsFields(_ state: ClipboardState) -> [String: Any] {
        ["keyboardAutoCapture": state.keyboardCapture, "appAutoCapture": state.appCapture]
    }

    private func historyChanged(_ version: Int64) {
        shell.send("history.changed", ["version": version])
    }

    private func status(_ message: String, error: Bool) {
        shell.send("capture.status", ["message": message, "level": error ? "error" : "info"])
    }

    private func showLaunchFailure() {
        shell.isHidden = true
        let label = UILabel()
        label.translatesAutoresizingMaskIntoConstraints = false
        label.text = "Clip History 界面暂时无法打开。"
        label.numberOfLines = 0
        view.addSubview(label)
        NSLayoutConstraint.activate([
            label.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            label.centerYAnchor.constraint(equalTo: view.centerYAnchor)
        ])
    }
}

private final class ClipboardPasteComponent: NshComponent {
    let view: UIView

    init(onPaste: @escaping ([NSItemProvider]) -> Void) {
        let receiver = PasteReceiver(compact: true, round: true, onPaste: onPaste)
        if #available(iOS 26.0, *) {
            let effect = UIGlassEffect()
            effect.isInteractive = true
            let glass = UIVisualEffectView(effect: effect)
            glass.cornerConfiguration = .capsule()
            receiver.translatesAutoresizingMaskIntoConstraints = false
            glass.contentView.addSubview(receiver)
            NSLayoutConstraint.activate([
                receiver.topAnchor.constraint(equalTo: glass.contentView.topAnchor, constant: 2),
                receiver.bottomAnchor.constraint(equalTo: glass.contentView.bottomAnchor, constant: -2),
                receiver.leadingAnchor.constraint(equalTo: glass.contentView.leadingAnchor, constant: 2),
                receiver.trailingAnchor.constraint(equalTo: glass.contentView.trailingAnchor, constant: -2)
            ])
            view = glass
        } else {
            view = receiver
        }
    }

    func setProp(_ name: String, _ value: Any?) {}
}

private final class ClipboardImageComponent: NshComponent {
    let view: UIView
    private let imageView = UIImageView()
    private let store: ClipboardStore
    private var clipID: Int64?
    private var thumbnail = true
    private var snippet = false
    private var loadTask: Task<Void, Never>?

    init(store: ClipboardStore) {
        self.store = store
        view = imageView
        imageView.contentMode = .scaleAspectFit
        imageView.clipsToBounds = true
        imageView.accessibilityLabel = "剪贴图片"
        imageView.isAccessibilityElement = true
    }

    func setProp(_ name: String, _ value: Any?) {
        switch name {
        case "clipID": clipID = (value as? String).flatMap(Int64.init)
        case "thumbnail": thumbnail = value as? Bool ?? true
        case "snippet": snippet = value as? Bool ?? false
        default: return
        }
        loadTask?.cancel()
        imageView.image = nil
        guard let clipID else { return }
        loadTask = Task { [weak self, store, thumbnail, snippet] in
            guard let image = try? await ClipboardTransfer.preview(clipID, store: store, thumbnail: thumbnail, snippet: snippet),
                  !Task.isCancelled else { return }
            self?.imageView.image = UIImage(cgImage: image)
        }
    }
}

private final class CollectionIconComponent: NshComponent {
    private let imageView = UIImageView()
    let view: UIView

    init() {
        view = imageView
        imageView.contentMode = .scaleAspectFit
        imageView.tintColor = .label
    }

    func setProp(_ name: String, _ value: Any?) {
        switch name {
        case "icon":
            imageView.image = CollectionIcon.image(value as? String ?? "folder")
        case "tint":
            switch value as? String {
            case "secondary": imageView.tintColor = .secondaryLabel
            case "white": imageView.tintColor = .white
            case "blue": imageView.tintColor = .systemBlue
            default: imageView.tintColor = .label
            }
        default: break
        }
    }
}
