import NativeShell
import UIKit

final class ClipboardHostViewController: UIViewController {
    private let shell = NshAppView()
    private let store = ClipboardStore()
    private let capture = ClipboardCapture()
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
        Task {
            guard let state = try? await store.state() else { return }
            historyChanged(state.version)
            guard state.appCapture, !isSaving, let attempt = capture.currentAttempt() else { return }
            save(attempt.providers, revision: attempt.revision, epoch: state.epoch)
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
            try await ClipboardTransfer.copy(clip, store: host.store, png: args["format"] as? String == "png")
            return ["copied": true]
        }
        handle("history.delete") { host, args in
            let state = try await host.store.delete(host.clipID(args))
            host.historyChanged(state.version)
            return ["version": state.version]
        }
        handle("history.clear") { host, _ in
            let state = try await host.store.clear()
            host.capture.reset()
            host.historyChanged(state.version)
            return ["version": state.version]
        }
        handle("settings.read") { host, _ in
            host.settingsFields(try await host.store.state())
        }
        handle("settings.update") { host, args in
            let appCapture = args["appAutoCapture"] as? Bool
            let state = try await host.store.settings(keyboard: args["keyboardAutoCapture"] as? Bool, app: appCapture)
            if appCapture == true { host.capture.reset() }
            return host.settingsFields(state)
        }
        handle("app.openSettings") { _, _ in
            guard let url = URL(string: UIApplication.openSettingsURLString),
                  await UIApplication.shared.open(url)
            else { throw ClipboardFailure(code: "settings", message: "请在系统设置中打开 ClipHistory。") }
            return ["opened": true]
        }
    }

    private func handle(
        _ name: String,
        operation: @escaping @MainActor (ClipboardHostViewController, [String: Any]) async throws -> [String: Any]
    ) {
        shell.handle(name) { [weak self] data, reply in
            guard let self else { return reply.reject("ClipHistory 已关闭。") }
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
        let batch = CaptureBatch(providers, store: store, source: .app, automatic: automatic, epoch: epoch)
        if !automatic { status("正在保存…", error: false) }
        Task {
            let result = await batch.run()
            isSaving = false
            if let revision, result.failed == 0 { capture.markCommitted(revision) }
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
        ["id": String(clip.id), "kind": clip.kind, "preview": clip.preview, "savedAt": clip.savedAt * 1_000]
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
        label.text = "ClipHistory 界面暂时无法打开。"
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
        view = PasteReceiver(onPaste: onPaste)
    }

    func setProp(_ name: String, _ value: Any?) {}
}

private final class ClipboardImageComponent: NshComponent {
    let view: UIView
    private let imageView = UIImageView()
    private let store: ClipboardStore
    private var clipID: Int64?
    private var thumbnail = true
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
        default: return
        }
        loadTask?.cancel()
        imageView.image = nil
        guard let clipID else { return }
        loadTask = Task { [weak self, store, thumbnail] in
            guard let image = try? await ClipboardTransfer.preview(clipID, store: store, thumbnail: thumbnail),
                  !Task.isCancelled else { return }
            self?.imageView.image = UIImage(cgImage: image)
        }
    }
}
