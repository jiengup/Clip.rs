import UIKit

private enum GalleryItem {
    case history(Clip)
    case snippet(SnippetSummary)
}

private enum HistoryFilter: CaseIterable {
    case all, text, image

    var title: String {
        switch self {
        case .all: return "全部"
        case .text: return "文本"
        case .image: return "图片"
        }
    }

    var image: UIImage? {
        switch self {
        case .all: return nil
        case .text: return UIImage(systemName: "text.alignleft")
        case .image: return UIImage(systemName: "photo")
        }
    }

    var kind: String? {
        switch self {
        case .all: return nil
        case .text: return "text"
        case .image: return "image"
        }
    }
}

private enum GallerySource {
    case history(HistoryFilter)
    case snippets(SnippetCollection?)
}

final class KeyboardViewController: UIInputViewController {
    private let writableStore = ClipboardStore()
    private let readOnlyStore = ClipboardStore(readOnly: true)
    private let capture = ClipboardCapture()
    private let gallery = UICollectionView(frame: .zero, collectionViewLayout: UICollectionViewFlowLayout())
    private let sourceMenu = UIButton(type: .system)
    private var source = GallerySource.history(.all)
    private let globe = UIButton(type: .system)
    private let status = UILabel()
    private let empty = UILabel()
    private let newItems = UIButton(type: .system)
    private var items: [GalleryItem] = []
    private var cursor: Int64?
    private var pagePending = false
    private var pageGeneration = 0
    private var visible = false
    private var saving = false
    private var captureEpoch: Int64?
    private var captureTimer: Task<Void, Never>?
    private var pendingCapture = false
    private var loadedVersion: Int64?
    private var loadedFullAccess: Bool?

    private var store: ClipboardStore { hasFullAccess ? writableStore : readOnlyStore }
    private var imageExportEnabled: Bool {
        hasFullAccess && Bundle.main.object(forInfoDictionaryKey: "ClipHistoryKeyboardImageExport") as? String == "YES"
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .secondarySystemBackground

        updateMenu()
        let top = UIView()
        sourceMenu.translatesAutoresizingMaskIntoConstraints = false
        top.addSubview(sourceMenu)
        NSLayoutConstraint.activate([
            top.heightAnchor.constraint(equalToConstant: 40),
            sourceMenu.centerXAnchor.constraint(equalTo: top.centerXAnchor),
            sourceMenu.topAnchor.constraint(equalTo: top.topAnchor),
            sourceMenu.bottomAnchor.constraint(equalTo: top.bottomAnchor),
            sourceMenu.widthAnchor.constraint(equalTo: top.widthAnchor, multiplier: 0.5)
        ])

        let layout = gallery.collectionViewLayout as! UICollectionViewFlowLayout
        layout.scrollDirection = .horizontal
        layout.minimumLineSpacing = 9
        gallery.backgroundColor = .clear
        gallery.alwaysBounceHorizontal = true
        gallery.showsHorizontalScrollIndicator = false
        gallery.delegate = self
        gallery.dataSource = self
        gallery.register(ClipboardGalleryCard.self, forCellWithReuseIdentifier: ClipboardGalleryCard.identifier)
        gallery.accessibilityLabel = "剪贴板卡片"

        empty.textAlignment = .center
        empty.font = .preferredFont(forTextStyle: .subheadline)
        empty.textColor = .secondaryLabel
        empty.numberOfLines = 2
        gallery.backgroundView = empty
        empty.isHidden = true

        status.font = .preferredFont(forTextStyle: .caption1)
        status.textColor = .secondaryLabel
        status.numberOfLines = 2
        status.isHidden = true
        newItems.setTitle("显示新条目", for: .normal)
        newItems.titleLabel?.font = .preferredFont(forTextStyle: .caption1)
        newItems.addTarget(self, action: #selector(filterChanged), for: .touchUpInside)
        newItems.isHidden = true

        let space = key("空格") { [weak self] in self?.textDocumentProxy.insertText(" ") }
        let delete = key("删除", icon: "delete.left") { [weak self] in self?.textDocumentProxy.deleteBackward() }
        let enter = key("回车", icon: "return", accent: true) { [weak self] in self?.textDocumentProxy.insertText("\n") }
        globe.setImage(UIImage(systemName: "globe"), for: .normal)
        globe.accessibilityLabel = "切换输入法"
        globe.tintColor = .label
        globe.addTarget(self, action: #selector(handleInputModeList(from:with:)), for: .allTouchEvents)
        let globeWidth = globe.widthAnchor.constraint(equalToConstant: 36)
        globeWidth.priority = .defaultHigh
        globeWidth.isActive = true
        globe.isHidden = !needsInputModeSwitchKey
        delete.widthAnchor.constraint(equalToConstant: 52).isActive = true
        enter.widthAnchor.constraint(equalToConstant: 65).isActive = true
        let keys = UIStackView(arrangedSubviews: [globe, space, delete, enter])
        keys.spacing = 7
        keys.heightAnchor.constraint(equalToConstant: 44).isActive = true

        let body = UIStackView(arrangedSubviews: [top, status, newItems, gallery, keys])
        body.axis = .vertical
        body.spacing = 7
        body.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(body)
        NSLayoutConstraint.activate([
            body.topAnchor.constraint(equalTo: view.topAnchor, constant: 6),
            body.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -6),
            body.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 10),
            body.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -10)
        ])
        let height = view.heightAnchor.constraint(equalToConstant: 260)
        height.priority = .defaultHigh
        height.isActive = true

        NotificationCenter.default.addObserver(
            self, selector: #selector(pasteboardChanged), name: UIPasteboard.changedNotification, object: nil
        )
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        visible = true
        if hasFullAccess {
            ClipboardPermissionEvidence.sharedDefaults?.set(true, forKey: ClipboardPermissionEvidence.keyboardKey)
        }
        capture.beginPresentation()
        Task {
            if hasFullAccess { _ = try? await writableStore.maintainHistory() }
            if case .snippets(let selected?) = source,
               let records = try? await store.collections().items,
               case .snippets(let current?) = source, current.id == selected.id, visible {
                source = .snippets(records.first { $0.id == selected.id })
                updateMenu()
            }
            guard visible else { return }
            refreshIfChanged()
            pasteboardChanged()
        }
        updateRelativeTimes()
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        visible = false
        captureTimer?.cancel()
    }

    private func updateRelativeTimes() {
        for case let card as ClipboardGalleryCard in gallery.visibleCells {
            card.updateRelativeTime()
        }
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        globe.isHidden = !needsInputModeSwitchKey
    }

    private func updateMenu() {
        let activeFilter: HistoryFilter?
        let activeCollection: SnippetCollection?
        let title: String
        let icon: UIImage?
        switch source {
        case .history(let filter):
            activeFilter = filter
            activeCollection = nil
            title = filter == .all ? "历史" : "历史 · \(filter.title)"
            icon = filter.image ?? UIImage(systemName: "clock.arrow.circlepath")
        case .snippets(let collection):
            activeFilter = nil
            activeCollection = collection
            title = collection?.name ?? "集合"
            icon = CollectionIcon.image(collection?.icon ?? "folder")
        }

        var configuration = UIButton.Configuration.plain()
        configuration.title = title + "  ⌄"
        configuration.image = icon
        configuration.imagePadding = 6
        configuration.preferredSymbolConfigurationForImage = UIImage.SymbolConfiguration(pointSize: 15)
        configuration.cornerStyle = .medium
        configuration.background.backgroundColor = .clear
        configuration.baseForegroundColor = .label
        sourceMenu.configuration = configuration
        sourceMenu.configurationUpdateHandler = { button in
            guard var configuration = button.configuration else { return }
            configuration.background.backgroundColor = button.isHighlighted ? .tertiarySystemFill : .clear
            button.configuration = configuration
        }
        sourceMenu.titleLabel?.lineBreakMode = .byTruncatingTail
        sourceMenu.accessibilityLabel = title
        sourceMenu.showsMenuAsPrimaryAction = true

        let history = UIMenu(title: "历史", image: UIImage(systemName: "clock.arrow.circlepath"),
                             children: HistoryFilter.allCases.map { filter in
            UIAction(title: filter.title, image: filter.image, state: activeFilter == filter ? .on : .off) { [weak self] _ in
                self?.select(.history(filter))
            }
        })
        let collections = UIMenu(title: "集合", image: UIImage(systemName: "folder"), children: [
            UIDeferredMenuElement.uncached { [weak self] complete in
                Task { @MainActor [weak self] in
                    guard let self else { complete([]); return }
                    let all = UIAction(title: "全部", state: activeFilter == nil && activeCollection == nil ? .on : .off) { [weak self] _ in
                        self?.select(.snippets(nil))
                    }
                    let records = (try? await self.store.collections().items) ?? []
                    complete([all] + records.map { collection in
                        UIAction(title: collection.name, image: CollectionIcon.image(collection.icon),
                                 state: activeCollection?.id == collection.id ? .on : .off) { [weak self] _ in
                            self?.select(.snippets(collection))
                        }
                    })
                }
            }
        ])
        sourceMenu.menu = UIMenu(children: [history, collections])
    }

    private func select(_ source: GallerySource) {
        self.source = source
        updateMenu()
        filterChanged()
    }

    @objc private func pasteboardChanged() {
        guard visible else { return }
        if saving {
            pendingCapture = true
            return
        }
        captureTimer?.cancel()
        captureTimer = Task { await captureCurrentIfEnabled() }
    }

    private func captureCurrentIfEnabled() async {
        guard hasFullAccess, let state = try? await writableStore.state(), visible, !Task.isCancelled else { return }
        if state.epoch != captureEpoch {
            capture.reset()
            captureEpoch = state.epoch
        }
        guard state.keyboardCapture else { return }
        if saving {
            pendingCapture = true
            return
        }
        do {
            guard let attempt = try capture.currentAttempt() else { return }
            save(attempt.providers, revision: attempt.revision, epoch: state.epoch)
        } catch {
            if (error as? ClipboardFailure)?.code == "pasteUnavailable" {
                ClipboardPermissionEvidence.sharedDefaults?.removeObject(forKey: ClipboardPermissionEvidence.pasteKey)
            }
            showStatus("无法自动读取剪贴板。请在 Clip History 的系统设置中允许从其他 App 粘贴。")
        }
    }

    private func save(_ providers: [NSItemProvider], revision: Int? = nil, epoch: Int64? = nil) {
        let automatic = revision != nil
        guard hasFullAccess, !saving else { return }
        guard !providers.isEmpty else {
            if !automatic { showStatus("剪贴板没有可保存的文字或图片。") }
            return
        }
        saving = true
        let batch = CaptureBatch(providers, store: writableStore, source: .keyboard, automatic: automatic, epoch: epoch)
        if !automatic { showStatus("正在保存…") }
        Task {
            let result = await batch.run()
            saving = false
            if let revision, result.failed == 0 {
                capture.markCommitted(revision)
                if result.version != nil {
                    ClipboardPermissionEvidence.sharedDefaults?.set(true, forKey: ClipboardPermissionEvidence.pasteKey)
                }
            }
            if pendingCapture {
                pendingCapture = false
                pasteboardChanged()
            }
            guard visible else { return }
            if let version = result.version, version != loadedVersion { showChangedHistory() }
            if !automatic || result.failed > 0 { showStatus(result.status) }
        }
    }

    private func refreshIfChanged() {
        let fullAccess = hasFullAccess
        guard loadedFullAccess == fullAccess, let loadedVersion else {
            refresh()
            return
        }
        let currentGeneration = pageGeneration
        let store = self.store
        Task {
            guard let version = try? await store.state().version, visible,
                  currentGeneration == pageGeneration, version != loadedVersion else { return }
            showChangedHistory()
        }
    }

    private func showChangedHistory() {
        if gallery.contentOffset.x > 32 {
            newItems.isHidden = false
        } else {
            refresh()
        }
    }

    private func refresh() {
        pageGeneration += 1
        pagePending = false
        loadedVersion = nil
        loadedFullAccess = hasFullAccess
        items.removeAll(keepingCapacity: true)
        cursor = nil
        empty.isHidden = true
        gallery.reloadData()
        gallery.setContentOffset(.zero, animated: false)
        newItems.isHidden = true
        loadPage()
    }

    private func loadPage() {
        guard !pagePending else { return }
        pagePending = true
        let generation = pageGeneration
        let before = cursor
        let store = self.store
        let source = self.source

        Task {
            do {
                let records: [GalleryItem]
                let next: Int64?
                let version: Int64
                let emptyMessage: String
                switch source {
                case .snippets(let collection):
                    emptyMessage = collection == nil ? "在 Clip History 主 App 添加常用文字" : "这个集合还没有内容"
                    let page = try await store.snippets(before: before, collection: collection?.id)
                    records = page.items.map(GalleryItem.snippet)
                    next = page.nextCursor
                    version = page.version
                case .history(let filter):
                    emptyMessage = "还没有可显示的历史"
                    let page = try await store.list(kind: filter.kind, before: before)
                    records = page.items.map(GalleryItem.history)
                    next = page.nextCursor
                    version = page.version
                }
                guard generation == pageGeneration else { return }
                pagePending = false
                if before == nil {
                    loadedVersion = version
                    items = records
                    gallery.reloadData()
                } else {
                    let start = items.count
                    items.append(contentsOf: records)
                    gallery.insertItems(at: (start..<items.count).map { IndexPath(item: $0, section: 0) })
                }
                cursor = next
                empty.text = emptyMessage
                empty.isHidden = !items.isEmpty
            } catch {
                guard generation == pageGeneration else { return }
                pagePending = false
                cursor = nil
                showStatus("暂时无法读取内容。")
            }
        }
    }

    @objc private func filterChanged() {
        showStatus(nil)
        refresh()
    }

    private func showStatus(_ message: String?) {
        status.text = message
        status.isHidden = message == nil
    }

    private func key(_ title: String, icon: String? = nil, accent: Bool = false, action: @escaping () -> Void) -> UIButton {
        var configuration = UIButton.Configuration.filled()
        configuration.baseBackgroundColor = accent ? .systemBlue : .systemBackground
        configuration.baseForegroundColor = accent ? .white : .label
        configuration.cornerStyle = .medium
        if let icon {
            configuration.image = UIImage(systemName: icon)
        } else {
            configuration.title = title
        }
        let button = UIButton(configuration: configuration, primaryAction: UIAction { _ in action() })
        button.accessibilityLabel = title
        return button
    }
}

extension KeyboardViewController: UICollectionViewDataSource, UICollectionViewDelegateFlowLayout {
    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        items.count
    }

    func collectionView(_ collectionView: UICollectionView, cellForItemAt indexPath: IndexPath) -> UICollectionViewCell {
        let card = collectionView.dequeueReusableCell(withReuseIdentifier: ClipboardGalleryCard.identifier, for: indexPath)
            as! ClipboardGalleryCard
        switch items[indexPath.item] {
        case .history(let clip):
            card.configure(clip, store: store)
        case .snippet(let snippet):
            if snippet.kind == "image" {
                card.showImage(snippet.id, title: snippet.title, store: store, snippet: true)
            } else {
                card.showText(snippet.preview, title: snippet.title)
            }
        }
        return card
    }

    func collectionView(_ collectionView: UICollectionView, layout collectionViewLayout: UICollectionViewLayout,
                        sizeForItemAt indexPath: IndexPath) -> CGSize {
        CGSize(width: min(150, max(112, collectionView.bounds.width * 0.39)),
               height: max(1, collectionView.bounds.height))
    }

    func collectionView(_ collectionView: UICollectionView, willDisplay cell: UICollectionViewCell, forItemAt indexPath: IndexPath) {
        if indexPath.item + 5 >= items.count, cursor != nil { loadPage() }
    }

    func collectionView(_ collectionView: UICollectionView, didSelectItemAt indexPath: IndexPath) {
        collectionView.deselectItem(at: indexPath, animated: true)
        let item = items[indexPath.item]
        let document = textDocumentProxy.documentIdentifier
        let store = self.store
        Task {
            do {
                let text: String
                switch item {
                case .snippet(let entry):
                    let snippet = try await store.snippet(entry.id)
                    if snippet.kind == "image" {
                        guard canCopyImage(to: document) else { return }
                        try await ClipboardTransfer.copy(snippet, store: store, maxBytes: ClipboardTransfer.keyboardImageLimit)
                        if visible { showStatus("图片已复制，在输入处选择粘贴。") }
                        return
                    }
                    text = snippet.text
                case .history(let entry):
                    let clip = try await store.detail(entry.id)
                    if let body = clip.text {
                        text = body
                    } else {
                        guard canCopyImage(to: document) else { return }
                        try await ClipboardTransfer.copy(clip, store: store, maxBytes: ClipboardTransfer.keyboardImageLimit)
                        if visible { showStatus("图片已复制，在输入处选择粘贴。") }
                        return
                    }
                }
                guard visible, textDocumentProxy.documentIdentifier == document else { return }
                textDocumentProxy.insertText(text)
            } catch {
                if visible { showStatus(error.localizedDescription) }
            }
        }
    }

    private func canCopyImage(to document: UUID) -> Bool {
        guard visible, textDocumentProxy.documentIdentifier == document else { return false }
        guard imageExportEnabled else {
            showStatus("请在主 App 中复制该图片。")
            return false
        }
        return true
    }
}
