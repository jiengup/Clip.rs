import Foundation

enum RelativeImportTime {
    static func label(savedAt: TimeInterval, now: TimeInterval = Date().timeIntervalSince1970) -> String {
        let seconds = max(0, Int(now - savedAt))
        switch seconds {
        case 0..<60: return "\(seconds) 秒前"
        case 60..<3_600: return "\(seconds / 60) 分钟前"
        case 3_600..<86_400: return "\(seconds / 3_600) 小时前"
        case 86_400..<2_592_000: return "\(seconds / 86_400) 天前"
        case 2_592_000..<31_536_000: return "不到 1 年前"
        default: return "\(seconds / 31_536_000) 年前"
        }
    }
}
