import UIKit

final class SaveActionViewController: UIViewController {
    private let descriptionLabel = UILabel()
    private let activity = UIActivityIndicatorView(style: .medium)
    private let done = UIButton(type: .system)
    private let retry = UIButton(type: .system)
    private var batch: CaptureBatch?
    private var started = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground

        descriptionLabel.text = "正在保存到 Clip History…"
        descriptionLabel.font = .preferredFont(forTextStyle: .body)
        descriptionLabel.adjustsFontForContentSizeCategory = true
        descriptionLabel.textAlignment = .center
        descriptionLabel.numberOfLines = 0

        done.setTitle("完成", for: .normal)
        done.addTarget(self, action: #selector(finish), for: .touchUpInside)
        retry.setTitle("重试未保存的条目", for: .normal)
        retry.addTarget(self, action: #selector(save), for: .touchUpInside)
        activity.hidesWhenStopped = true
        done.isHidden = true
        retry.isHidden = true

        let stack = UIStackView(arrangedSubviews: [descriptionLabel, activity, retry, done])
        stack.axis = .vertical
        stack.spacing = 16
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        let area = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            stack.centerYAnchor.constraint(equalTo: area.centerYAnchor),
            stack.leadingAnchor.constraint(equalTo: area.leadingAnchor, constant: 24),
            stack.trailingAnchor.constraint(equalTo: area.trailingAnchor, constant: -24)
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !started else { return }
        started = true
        let providers = (extensionContext?.inputItems ?? [])
            .compactMap { $0 as? NSExtensionItem }
            .flatMap { item -> [NSItemProvider] in
                if let attachments = item.attachments, !attachments.isEmpty { return attachments }
                return item.attributedContentText.map { [NSItemProvider(object: $0.string as NSString)] } ?? []
            }
        guard !providers.isEmpty else {
            descriptionLabel.text = ClipboardFailure.unsupported.message
            done.isHidden = false
            return
        }
        batch = CaptureBatch(providers, store: ClipboardStore(), source: .share, automatic: false)
        save()
    }

    @objc private func save() {
        guard let batch else { return }
        descriptionLabel.text = "正在保存到 Clip History…"
        done.isHidden = true
        retry.isHidden = true
        activity.startAnimating()
        Task {
            let result = await batch.run()
            activity.stopAnimating()
            guard result.failed > 0 else {
                finish()
                return
            }
            descriptionLabel.text = result.status
            done.isHidden = false
            retry.isHidden = false
        }
    }

    @objc private func finish() {
        extensionContext?.completeRequest(returningItems: nil)
    }
}
