import UIKit

final class KeyboardViewController: UIInputViewController {
    private let writableStore = ClipboardStore()
    private let readOnlyStore = ClipboardStore(readOnly: true)
    private let capture = ClipboardCapture()
    private let list = UITableView(frame: .zero, style: .plain)
    private let filters = UISegmentedControl(items: ["全部", "文本", "图片"])
    private let modeButton = UIButton(type: .system)
    private let globe = UIButton(type: .system)
    private let status = UILabel()
    private let newItems = UIButton(type: .system)
    private let typing = UIStackView()
    private let pasteHolder = UIStackView()
    private var items: [Clip] = []
    private var cursor: Int64?
    private var pagePending = false
    private var pageGeneration = 0
    private var visible = false
    private var typingMode = false
    private var alternateKeys = false
    private var shifted = false
    private var saving = false
    private var captureEpoch: Int64?
    private var captureTimer: Task<Void, Never>?
    private var pendingCapture = false
    private var loadedVersion: Int64?
    private var loadedFullAccess: Bool?
    private var imageExportEnabled: Bool {
        hasFullAccess && (
            Bundle.main.object(forInfoDictionaryKey: "ClipHistoryKeyboardImageExport") as? String == "YES"
        )
    }

    private var store: ClipboardStore { hasFullAccess ? writableStore : readOnlyStore }

    private var kind: String? {
        switch filters.selectedSegmentIndex {
        case 1: return "text"
        case 2: return "image"
        default: return nil
        }
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .secondarySystemBackground

        filters.selectedSegmentIndex = 0
        filters.accessibilityLabel = "剪贴历史筛选"
        filters.addTarget(self, action: #selector(filterChanged), for: .valueChanged)
        modeButton.setTitle("键盘", for: .normal)
        modeButton.addTarget(self, action: #selector(toggleMode), for: .touchUpInside)
        modeButton.setContentCompressionResistancePriority(.required, for: .horizontal)
        modeButton.accessibilityHint = "切换到基础字符键盘"

        globe.setImage(UIImage(systemName: "globe"), for: .normal)
        globe.accessibilityLabel = "切换输入法"
        globe.addTarget(self, action: #selector(handleInputModeList(from:with:)), for: .allTouchEvents)
        globe.widthAnchor.constraint(equalToConstant: 36).isActive = true

        let toolbar = UIStackView(arrangedSubviews: [filters, modeButton, globe])
        toolbar.alignment = .center
        toolbar.spacing = 8

        list.backgroundColor = .clear
        list.delegate = self
        list.dataSource = self
        list.rowHeight = 46
        list.register(KeyboardHistoryCell.self, forCellReuseIdentifier: KeyboardHistoryCell.identifier)
        list.accessibilityLabel = "剪贴历史"

        typing.axis = .vertical
        typing.spacing = 4
        typing.distribution = .fillEqually
        typing.isHidden = true
        buildTypingKeys()

        status.font = .preferredFont(forTextStyle: .caption1)
        status.adjustsFontForContentSizeCategory = true
        status.textColor = .secondaryLabel
        status.numberOfLines = 2
        status.isHidden = true

        newItems.setTitle("显示新条目", for: .normal)
        newItems.addTarget(self, action: #selector(filterChanged), for: .touchUpInside)
        newItems.isHidden = true

        let paste = PasteReceiver { [weak self] providers in
            self?.save(providers)
        }
        pasteHolder.addArrangedSubview(paste)
        pasteHolder.axis = .vertical
        pasteHolder.alignment = .leading
        NSLayoutConstraint.activate([
            paste.widthAnchor.constraint(equalToConstant: 100),
            paste.heightAnchor.constraint(equalToConstant: 32)
        ])

        let stack = UIStackView(arrangedSubviews: [toolbar, status, newItems, list, pasteHolder, typing])
        stack.axis = .vertical
        stack.spacing = 4
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: view.topAnchor, constant: 5),
            stack.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -5),
            stack.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 8),
            stack.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -8)
        ])
        NotificationCenter.default.addObserver(
            self, selector: #selector(pasteboardChanged), name: UIPasteboard.changedNotification, object: nil
        )

        let height = view.heightAnchor.constraint(equalToConstant: 246)
        height.priority = .defaultHigh
        height.isActive = true
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        globe.isHidden = !needsInputModeSwitchKey
        pasteHolder.isHidden = typingMode || !hasFullAccess
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        visible = true
        refreshIfChanged()
        pasteboardChanged()
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        visible = false
        captureTimer?.cancel()
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        globe.isHidden = !needsInputModeSwitchKey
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
        guard let attempt = capture.currentAttempt() else { return }
        save(attempt.providers, revision: attempt.revision, epoch: state.epoch)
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
            if let revision, result.failed == 0 { capture.markCommitted(revision) }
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
        if list.contentOffset.y > 32 && !typingMode {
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
        list.reloadData()
        list.setContentOffset(.zero, animated: false)
        newItems.isHidden = true
        loadPage()
    }

    private func loadPage() {
        guard !pagePending else { return }
        pagePending = true
        let currentGeneration = pageGeneration
        let before = cursor
        let store = self.store
        let kind = self.kind

        Task {
            do {
                let page = try await store.list(kind: kind, before: before)
                guard currentGeneration == pageGeneration else { return }
                pagePending = false
                cursor = page.nextCursor
                if before == nil {
                    loadedVersion = page.version
                    items = page.items
                    list.reloadData()
                    if items.isEmpty && status.isHidden { showStatus("还没有可显示的历史。") }
                    if !items.isEmpty && status.text == "还没有可显示的历史。" { showStatus(nil) }
                    return
                }
                let start = items.count
                items.append(contentsOf: page.items)
                list.insertRows(at: (start..<items.count).map { IndexPath(row: $0, section: 0) }, with: .none)
            } catch {
                guard currentGeneration == pageGeneration else { return }
                pagePending = false
                cursor = nil
                if before == nil, !hasFullAccess {
                    showStatus("可在“键盘”模式输入，或从主 App 和分享菜单保存。")
                } else {
                    showStatus("暂时无法打开历史，请稍后再试。")
                }
            }
        }
    }

    @objc private func filterChanged() {
        showStatus(nil)
        refresh()
    }

    @objc private func toggleMode() {
        typingMode.toggle()
        typing.isHidden = !typingMode
        list.isHidden = typingMode
        pasteHolder.isHidden = typingMode || !hasFullAccess
        newItems.isHidden = true
        filters.isHidden = typingMode
        modeButton.setTitle(typingMode ? "历史" : "键盘", for: .normal)
        modeButton.accessibilityHint = typingMode ? "切换到剪贴历史" : "切换到基础字符键盘"
        showStatus(nil)
        if !typingMode { refresh() }
    }

    private func showStatus(_ message: String?) {
        status.text = message
        status.isHidden = message == nil || typingMode
    }

    private func buildTypingKeys() {
        for row in typing.arrangedSubviews { row.removeFromSuperview() }
        let letterRows = ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
        let symbolRows = ["1234567890", "@#$%&-+()", ".,?!'/:\\"]
        for characters in alternateKeys ? symbolRows : letterRows {
            let row = characters.map { character in
                let text = shifted && !alternateKeys ? String(character).uppercased() : String(character)
                return key(text) { [weak self] in
                    guard let self else { return }
                    textDocumentProxy.insertText(text)
                    if shifted && !alternateKeys {
                        shifted = false
                        buildTypingKeys()
                    }
                }
            }
            typing.addArrangedSubview(makeRow(row))
        }

        typing.addArrangedSubview(makeRow([
            key(alternateKeys ? "ABC" : "123", label: "切换数字与字母") { [weak self] in
                guard let self else { return }
                alternateKeys.toggle()
                buildTypingKeys()
            },
            key("⇧", label: "切换大小写") { [weak self] in
                guard let self, !alternateKeys else { return }
                shifted.toggle()
                buildTypingKeys()
            },
            key("空格") { [weak self] in self?.textDocumentProxy.insertText(" ") },
            key("⌫", label: "删除") { [weak self] in self?.textDocumentProxy.deleteBackward() },
            key("回车") { [weak self] in self?.textDocumentProxy.insertText("\n") }
        ]))
    }

    private func key(_ title: String, label: String? = nil, action: @escaping () -> Void) -> UIButton {
        let button = UIButton(type: .system)
        button.setTitle(title, for: .normal)
        button.accessibilityLabel = label ?? title
        button.backgroundColor = .systemBackground
        button.layer.cornerRadius = 5
        button.addAction(UIAction { _ in action() }, for: .touchUpInside)
        return button
    }

    private func makeRow(_ buttons: [UIButton]) -> UIStackView {
        let row = UIStackView(arrangedSubviews: buttons)
        row.spacing = 4
        row.distribution = .fillEqually
        return row
    }
}

extension KeyboardViewController: UITableViewDelegate, UITableViewDataSource {
    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        items.count
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        guard let cell = tableView.dequeueReusableCell(withIdentifier: KeyboardHistoryCell.identifier, for: indexPath)
            as? KeyboardHistoryCell else { return UITableViewCell() }
        cell.configure(items[indexPath.row], store: store, imageExportEnabled: imageExportEnabled)
        return cell
    }

    func tableView(_ tableView: UITableView, willDisplay cell: UITableViewCell, forRowAt indexPath: IndexPath) {
        if indexPath.row + 5 >= items.count, cursor != nil { loadPage() }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let row = items[indexPath.row]
        let document = textDocumentProxy.documentIdentifier
        let store = self.store
        Task {
            do {
                let clip = try await store.detail(row.id)
                guard visible else { return }
                if let text = clip.text {
                    guard textDocumentProxy.documentIdentifier == document else { return }
                    textDocumentProxy.insertText(text)
                } else if imageExportEnabled {
                    try await ClipboardTransfer.copy(clip, store: store, maxBytes: ClipboardTransfer.keyboardImageLimit)
                    if visible { showStatus("图片已复制，在输入处选择粘贴。") }
                } else {
                    showStatus("请在 ClipHistory 主 App 中复制该图片。")
                }
            } catch {
                showStatus(row.kind == "image" ? "请在 ClipHistory 主 App 中复制该图片。" : "该条目暂无法使用。")
            }
        }
    }
}

private final class KeyboardHistoryCell: UITableViewCell {
    static let identifier = "ClipboardHistory"
    private let glyph = UIImageView()
    private let title = UILabel()
    private var imageTask: Task<Void, Never>?

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        backgroundColor = .clear
        glyph.contentMode = .scaleAspectFit
        glyph.tintColor = .secondaryLabel
        glyph.clipsToBounds = true
        title.font = .preferredFont(forTextStyle: .body)
        title.adjustsFontForContentSizeCategory = true
        title.lineBreakMode = .byTruncatingTail

        let stack = UIStackView(arrangedSubviews: [glyph, title])
        stack.alignment = .center
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(stack)
        NSLayoutConstraint.activate([
            glyph.widthAnchor.constraint(equalToConstant: 30),
            glyph.heightAnchor.constraint(equalToConstant: 32),
            stack.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 4),
            stack.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -4),
            stack.centerYAnchor.constraint(equalTo: contentView.centerYAnchor)
        ])
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    required init?(coder: NSCoder) { nil }

    override func prepareForReuse() {
        super.prepareForReuse()
        imageTask?.cancel()
        imageTask = nil
        glyph.image = nil
    }

    func configure(_ clip: Clip, store: ClipboardStore, imageExportEnabled: Bool) {
        imageTask?.cancel()
        let isImage = clip.kind == "image"
        title.text = isImage ? (imageExportEnabled ? "复制图片" : "图片") : clip.preview
        accessibilityLabel = title.text
        glyph.image = UIImage(systemName: isImage ? "photo" : "text.alignleft")
        guard isImage else { return }
        imageTask = Task { [weak self] in
            guard let image = try? await ClipboardTransfer.preview(clip.id, store: store, thumbnail: true),
                  !Task.isCancelled else { return }
            self?.glyph.image = UIImage(cgImage: image)
        }
    }
}
