import NativeShell
import UIKit

final class NativeHistoryList: NSObject, NshComponent, UITableViewDelegate {
    private struct Item: Equatable {
        let id: String
        let title: String
        let date: Date
        let isImage: Bool

        init?(_ fields: [String: Any]) {
            guard let id = fields["id"] as? String, let savedAt = fields["savedAt"] as? Double else { return nil }
            self.id = id
            date = Date(timeIntervalSince1970: savedAt / 1_000)
            isImage = fields["kind"] as? String == "image"
            title = fields["title"] as? String ?? (isImage ? "图片" : fields["preview"] as? String ?? "")
        }
    }

    private static let dateFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "zh_CN")
        formatter.dateStyle = .medium
        formatter.timeStyle = .short
        return formatter
    }()

    private let table = UITableView(frame: .zero, style: .insetGrouped)
    private let context: NshComponentContext
    private let store: ClipboardStore
    private let refresh = UIRefreshControl()
    private lazy var data = UITableViewDiffableDataSource<Int, String>(tableView: table) { [weak self] table, _, id in
        let cell = table.dequeueReusableCell(withIdentifier: "history") as! HistoryCell
        if let self, let item = items[id] {
            cell.display(
                id: id, title: item.title, date: Self.dateFormatter.string(from: item.date),
                isImage: item.isImage, store: store
            )
        }
        return cell
    }
    private var items: [String: Item] = [:]
    private var loading = false
    private var hasMore = false
    var view: UIView { table }

    init(_ context: NshComponentContext, store: ClipboardStore) {
        self.context = context
        self.store = store
        super.init()
        table.backgroundColor = .clear
        table.contentInsetAdjustmentBehavior = .never
        table.contentInset.bottom = 92
        table.verticalScrollIndicatorInsets.bottom = 76
        table.keyboardDismissMode = .onDrag
        table.rowHeight = UITableView.automaticDimension
        table.estimatedRowHeight = 76
        table.sectionHeaderTopPadding = 0
        table.sectionHeaderHeight = .leastNonzeroMagnitude
        table.sectionFooterHeight = .leastNonzeroMagnitude
        // Inset-grouped tables otherwise reserve their default space above the first section.
        table.tableHeaderView = UIView(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
        table.register(HistoryCell.self, forCellReuseIdentifier: "history")
        table.delegate = self
        table.refreshControl = refresh
        refresh.addAction(UIAction { _ in context.emit("refresh", [:]) }, for: .valueChanged)
    }

    func setProp(_ name: String, _ value: Any?) {
        switch name {
        case "items":
            let records = (value as? [[String: Any]] ?? []).compactMap(Item.init)
            let changed = records.filter { items[$0.id] != nil && items[$0.id] != $0 }.map(\.id)
            items = Dictionary(uniqueKeysWithValues: records.map { ($0.id, $0) })
            var snapshot = NSDiffableDataSourceSnapshot<Int, String>()
            snapshot.appendSections([0])
            snapshot.appendItems(records.map(\.id))
            snapshot.reconfigureItems(changed)
            data.apply(snapshot, animatingDifferences: false)
        case "hasMore":
            hasMore = value as? Bool ?? false
        case "loading":
            loading = value as? Bool ?? false
            if !loading { refresh.endRefreshing() }
        default: break
        }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        if let id = data.itemIdentifier(for: indexPath) { emit("open", id: id) }
    }

    func tableView(_ tableView: UITableView, willDisplay cell: UITableViewCell, forRowAt indexPath: IndexPath) {
        if hasMore, !loading, indexPath.row + 5 >= items.count {
            context.emit("more", [:])
        }
    }

    func tableView(_ tableView: UITableView, leadingSwipeActionsConfigurationForRowAt indexPath: IndexPath) -> UISwipeActionsConfiguration? {
        guard let id = data.itemIdentifier(for: indexPath) else { return nil }
        let edit = swipeAction("编辑", icon: "pencil", color: .systemBlue, id: id, event: "edit")
        let add = swipeAction("添加", icon: "folder.badge.plus", color: .systemGray, id: id, event: "add")
        let swipe = UISwipeActionsConfiguration(actions: [edit, add])
        swipe.performsFirstActionWithFullSwipe = false
        return swipe
    }

    func tableView(_ tableView: UITableView, trailingSwipeActionsConfigurationForRowAt indexPath: IndexPath) -> UISwipeActionsConfiguration? {
        guard let id = data.itemIdentifier(for: indexPath) else { return nil }
        let remove = swipeAction("删除", icon: "trash", color: .systemRed, id: id, event: "delete", destructive: true)
        let swipe = UISwipeActionsConfiguration(actions: [remove])
        swipe.performsFirstActionWithFullSwipe = false
        return swipe
    }

    func tableView(
        _ tableView: UITableView, contextMenuConfigurationForRowAt indexPath: IndexPath, point: CGPoint
    ) -> UIContextMenuConfiguration? {
        guard let id = data.itemIdentifier(for: indexPath) else { return nil }
        return UIContextMenuConfiguration(actionProvider: { [weak self] _ in
            UIMenu(children: [
                UIAction(title: "编辑", image: UIImage(systemName: "pencil")) { _ in self?.emit("edit", id: id) },
                UIAction(title: "添加到集合", image: UIImage(systemName: "folder.badge.plus")) { _ in self?.emit("add", id: id) },
                UIAction(title: "删除", image: UIImage(systemName: "trash"), attributes: .destructive) { _ in
                    self?.emit("delete", id: id)
                }
            ])
        })
    }

    private func emit(_ action: String, id: String) {
        context.emit("action", ["action": action, "id": id])
    }

    private func swipeAction(_ title: String, icon: String, color: UIColor, id: String, event: String, destructive: Bool = false) -> UIContextualAction {
        let action = UIContextualAction(style: destructive ? .destructive : .normal, title: title) { [weak self] _, _, done in
            done(!destructive)
            self?.emit(event, id: id)
        }
        action.image = UIImage(systemName: icon)
        action.backgroundColor = color
        return action
    }
}

private final class HistoryCell: UITableViewCell {
    private var imageTask: Task<Void, Never>?

    override func prepareForReuse() {
        super.prepareForReuse()
        imageTask?.cancel()
    }

    func display(id: String, title: String, date: String, isImage: Bool, store: ClipboardStore) {
        imageTask?.cancel()
        var content = defaultContentConfiguration()
        content.text = title
        content.textProperties.numberOfLines = 2
        content.secondaryText = date
        content.secondaryTextProperties.color = .secondaryLabel
        content.directionalLayoutMargins = .init(top: 12, leading: 16, bottom: 12, trailing: 16)
        accessoryType = .disclosureIndicator
        if isImage { content.image = UIImage(systemName: "photo") }
        contentConfiguration = content
        guard isImage, let id = Int64(id) else { return }
        imageTask = Task { [weak self] in
            guard let image = try? await ClipboardTransfer.preview(id, store: store, thumbnail: true),
                  !Task.isCancelled else { return }
            let source = UIImage(cgImage: image)
            content.image = await source.byPreparingThumbnail(ofSize: CGSize(width: 54, height: 54)) ?? source
            guard !Task.isCancelled else { return }
            content.imageProperties.maximumSize = CGSize(width: 54, height: 54)
            content.imageProperties.cornerRadius = 9
            self?.contentConfiguration = content
        }
    }
}
