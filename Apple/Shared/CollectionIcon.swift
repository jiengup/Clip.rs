import UIKit

@MainActor
enum CollectionIcon {
    static func image(_ value: String) -> UIImage {
        if let symbol = UIImage(systemName: value) {
            return symbol
        }
        let size = CGSize(width: 20, height: 20)
        let text = NSAttributedString(string: value, attributes: [.font: UIFont.systemFont(ofSize: 16)])
        let image = UIGraphicsImageRenderer(size: size).image { _ in
            let bounds = text.size()
            text.draw(at: CGPoint(x: (size.width - bounds.width) / 2, y: (size.height - bounds.height) / 2))
        }
        return image.withRenderingMode(.alwaysOriginal)
    }
}
