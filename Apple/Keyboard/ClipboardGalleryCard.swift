import UIKit

final class ClipboardGalleryCard: UICollectionViewCell {
    static let identifier = "ClipboardGalleryCard"

    private let heading = UILabel()
    private let preview = UILabel()
    private let picture = UIImageView()
    private let time = UILabel()
    private var savedAt: TimeInterval?
    private var imageTask: Task<Void, Never>?

    override init(frame: CGRect) {
        super.init(frame: frame)
        contentView.backgroundColor = .systemBackground
        contentView.layer.cornerRadius = 12
        contentView.layer.cornerCurve = .continuous
        contentView.clipsToBounds = true

        heading.font = .preferredFont(forTextStyle: .caption1)
        heading.textColor = .secondaryLabel
        heading.lineBreakMode = .byTruncatingTail
        preview.font = .preferredFont(forTextStyle: .subheadline)
        preview.numberOfLines = 4
        preview.lineBreakMode = .byTruncatingTail
        picture.contentMode = .scaleAspectFill
        picture.clipsToBounds = true
        picture.layer.cornerRadius = 6

        time.font = .monospacedDigitSystemFont(ofSize: 10, weight: .regular)
        time.textColor = .secondaryLabel
        time.textAlignment = .right
        time.isHidden = true

        let layout = UIStackView(arrangedSubviews: [heading, preview, picture, UIView(), time])
        layout.axis = .vertical
        layout.spacing = 5
        layout.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(layout)
        NSLayoutConstraint.activate([
            layout.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 9),
            layout.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 10),
            layout.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -10),
            layout.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -7),
            picture.heightAnchor.constraint(lessThanOrEqualToConstant: 80)
        ])
        picture.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        preview.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        isAccessibilityElement = true
        accessibilityTraits = .button
    }

    required init?(coder: NSCoder) { nil }

    override func prepareForReuse() {
        super.prepareForReuse()
        imageTask?.cancel()
        imageTask = nil
        picture.image = nil
        savedAt = nil
        updateRelativeTime()
    }

    func showText(_ text: String, title: String = "") {
        heading.text = title
        heading.isHidden = title.isEmpty
        preview.text = text
        preview.isHidden = false
        picture.isHidden = true
        accessibilityLabel = title.isEmpty ? text : "\(title)，\(text)"
    }

    func configure(_ clip: Clip, store: ClipboardStore) {
        savedAt = clip.savedAt
        if clip.kind != "image" {
            showText(clip.preview)
            updateRelativeTime()
            return
        }
        showImage(clip.id, store: store)
        updateRelativeTime()
    }

    func showImage(_ id: Int64, title: String = "", store: ClipboardStore, snippet: Bool = false) {
        heading.text = title
        heading.isHidden = title.isEmpty
        preview.isHidden = true
        picture.isHidden = false
        picture.image = UIImage(systemName: "photo")
        accessibilityLabel = "\(title.isEmpty ? "图片" : title)，轻点复制"
        imageTask = Task { [weak self] in
            guard let image = try? await ClipboardTransfer.preview(id, store: store, thumbnail: true, snippet: snippet),
                  !Task.isCancelled else { return }
            self?.picture.image = UIImage(cgImage: image)
        }
    }
    func updateRelativeTime() {
        time.isHidden = savedAt == nil
        time.text = savedAt.map { RelativeImportTime.label(savedAt: $0) }
        accessibilityValue = time.text
    }
}
