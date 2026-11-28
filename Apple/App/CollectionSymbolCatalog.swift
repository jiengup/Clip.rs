import Foundation

enum CollectionSymbolCatalog {
    // This resource contains public SF Symbol names and their minimum iOS
    // versions. The app renders each name through UIImage(systemName:).
    static let available: [String] = {
        guard let url = Bundle.main.url(forResource: "CollectionSymbols", withExtension: "json"),
              let data = try? Data(contentsOf: url),
              let releases = try? JSONDecoder().decode([String: [String]].self, from: data) else { return [] }

        return releases
            .filter { release, _ in
                let parts = release.split(separator: ".").compactMap { Int($0) }
                guard parts.count >= 2 else { return false }
                let minimum = OperatingSystemVersion(
                    majorVersion: parts[0], minorVersion: parts[1], patchVersion: parts.count > 2 ? parts[2] : 0
                )
                return ProcessInfo.processInfo.isOperatingSystemAtLeast(minimum)
            }
            .flatMap(\.value)
            .sorted()
    }()
}
