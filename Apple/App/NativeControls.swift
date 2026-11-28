import NativeShell
import UIKit

final class NativeTabBar: NSObject, NshComponent, UITabBarDelegate {
    let view = UIView()
    private let bar = UITabBar()
    private let context: NshComponentContext
    private var index = 0

    init(_ context: NshComponentContext) {
        self.context = context
        super.init()
        bar.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(bar)
        NSLayoutConstraint.activate([
            bar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            bar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            bar.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            bar.heightAnchor.constraint(equalToConstant: 64)
        ])
        if #available(iOS 26.0, *) {
            bar.transform = CGAffineTransform(scaleX: 1.15, y: 1.15)
        }
        bar.delegate = self
        bar.tintColor = .systemBlue

        let appearance = bar.standardAppearance.copy() as! UITabBarAppearance
        appearance.stackedItemPositioning = .fill
        let font = UIFontMetrics(forTextStyle: .caption1).scaledFont(
            for: .systemFont(ofSize: 12, weight: .medium), maximumPointSize: 16
        )
        for layout in [appearance.stackedLayoutAppearance, appearance.inlineLayoutAppearance, appearance.compactInlineLayoutAppearance] {
            for state in [layout.normal, layout.selected] {
                var attributes = state.titleTextAttributes
                attributes[.font] = font
                state.titleTextAttributes = attributes
            }
        }
        appearance.stackedLayoutAppearance.normal.titlePositionAdjustment = UIOffset(horizontal: 0, vertical: 2)
        appearance.stackedLayoutAppearance.selected.titlePositionAdjustment = UIOffset(horizontal: 0, vertical: 2)
        bar.standardAppearance = appearance
        bar.scrollEdgeAppearance = appearance
        bar.itemPositioning = .fill
    }

    func setProp(_ name: String, _ value: Any?) {
        switch name {
        case "tabs":
            let symbolStyle = UIImage.SymbolConfiguration(pointSize: 18, weight: .medium)
            bar.items = (value as? [[String: String]] ?? []).enumerated().compactMap { offset, item in
                guard let label = item["label"], let icon = item["icon"] else { return nil }
                let symbol = UIImage(systemName: icon, withConfiguration: symbolStyle)
                let entry = UITabBarItem(title: label, image: symbol, tag: offset)
                entry.imageInsets = UIEdgeInsets(top: -2, left: 0, bottom: 2, right: 0)
                return entry
            }
        case "index": index = value as? Int ?? 0
        default: return
        }
        bar.selectedItem = bar.items?.first { $0.tag == index }
    }

    func tabBar(_ tabBar: UITabBar, didSelect item: UITabBarItem) {
        context.emit("select", ["index": item.tag])
    }
}

final class NativeMenuButton: NshComponent {
    private let button = UIButton(type: .system)
    private let context: NshComponentContext
    private var icon: String?
    private var title: String?
    var view: UIView { button }

    init(_ context: NshComponentContext) {
        self.context = context
        button.showsMenuAsPrimaryAction = true
        button.preferredMenuElementOrder = .fixed
        button.addAction(UIAction { [weak self] _ in
            if let self, button.menu == nil { self.context.emit("select", ["id": "press"]) }
        }, for: .primaryActionTriggered)
        configure()
    }

    func setProp(_ name: String, _ value: Any?) {
        switch name {
        case "icon": icon = value as? String; configure()
        case "title": title = value as? String; configure()
        case "label": button.accessibilityLabel = value as? String
        case "disabled": button.isEnabled = !(value as? Bool ?? false)
        case "items": setMenu(value as? [[String: Any]] ?? [])
        default: break
        }
    }

    private func configure() {
        var configuration: UIButton.Configuration
        if title != nil {
            configuration = .plain()
            configuration.imagePlacement = .trailing
            configuration.imagePadding = 6
        } else if #available(iOS 26.0, *) {
            configuration = .glass()
        } else {
            configuration = .tinted()
            configuration.baseBackgroundColor = .secondarySystemFill
        }
        configuration.title = title
        configuration.baseForegroundColor = title == nil ? .label : .secondaryLabel
        configuration.image = icon.flatMap { UIImage(systemName: $0) }
        configuration.preferredSymbolConfigurationForImage = .init(pointSize: title == nil ? 19 : 12, weight: .medium)
        configuration.cornerStyle = .capsule
        configuration.contentInsets = .zero
        button.configuration = configuration
    }

    private func setMenu(_ items: [[String: Any]]) {
        let actions = items.compactMap { item -> UIAction? in
            guard let id = item["id"] as? String, let label = item["label"] as? String else { return nil }
            let image = (item["icon"] as? String).flatMap { UIImage(systemName: $0) }
            return UIAction(title: label, image: image, state: item["selected"] as? Bool == true ? .on : .off) { [weak self] _ in
                self?.context.emit("select", ["id": id])
            }
        }
        button.menu = actions.isEmpty ? nil : UIMenu(children: actions)
    }
}

final class NativeSwitch: NshComponent {
    private let control = UISwitch()
    private var checked = false
    private var hasInitialValue = false
    var view: UIView { control }

    init(_ context: NshComponentContext) {
        control.addAction(UIAction { [weak control] _ in
            if let control { context.emit("change", ["checked": control.isOn]) }
        }, for: .valueChanged)
    }

    func setProp(_ name: String, _ value: Any?) {
        switch name {
        case "checked":
            checked = value as? Bool ?? false
            updateSelection()
            hasInitialValue = true
        case "label": control.accessibilityLabel = value as? String
        case "disabled":
            control.isEnabled = !(value as? Bool ?? false)
            if control.isEnabled { updateSelection() }
        default: break
        }
    }

    private func updateSelection() {
        let animate = hasInitialValue && control.window != nil && !UIAccessibility.isReduceMotionEnabled
        control.setOn(checked, animated: animate)
    }
}

final class NativeSegments: NshComponent {
    private let control = UISegmentedControl()
    private var index = 0
    var view: UIView { control }

    init(_ context: NshComponentContext) {
        control.addAction(UIAction { [weak control] _ in
            if let control { context.emit("select", ["index": control.selectedSegmentIndex]) }
        }, for: .valueChanged)
    }

    func setProp(_ name: String, _ value: Any?) {
        switch name {
        case "labels":
            control.removeAllSegments()
            for (index, label) in (value as? [String] ?? []).enumerated() {
                control.insertSegment(withTitle: label, at: index, animated: false)
            }
        case "index": index = value as? Int ?? 0
        default: return
        }
        control.selectedSegmentIndex = index
    }
}

final class NativeSelectableText: NshComponent {
    private let text: SelectableTextView
    var view: UIView { text }

    init(_ context: NshComponentContext) {
        text = SelectableTextView(context: context)
    }

    func setProp(_ name: String, _ value: Any?) {
        if name == "body" {
            text.text = value as? String
            text.setNeedsLayout()
        }
    }
}

private final class SelectableTextView: UITextView {
    private let context: NshComponentContext
    private var measuredHeight: CGFloat = 0

    init(context: NshComponentContext) {
        self.context = context
        super.init(frame: .zero, textContainer: nil)
        isEditable = false
        isSelectable = true
        isScrollEnabled = false
        backgroundColor = .clear
        textColor = .label
        font = .preferredFont(forTextStyle: .body)
        adjustsFontForContentSizeCategory = true
        textContainerInset = .zero
        textContainer.lineFragmentPadding = 0
        context.setSize(CGSize(width: 0, height: 24))
    }

    required init?(coder: NSCoder) { nil }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0 else { return }
        let height = ceil(sizeThatFits(CGSize(width: bounds.width, height: .greatestFiniteMagnitude)).height)
        guard height != measuredHeight else { return }
        measuredHeight = height
        context.setSize(CGSize(width: bounds.width, height: height))
    }
}
