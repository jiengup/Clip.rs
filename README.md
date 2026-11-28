# ClipHistory

ClipHistory 是面向 iPhone 的本地剪贴板历史。复制后切到 ClipHistory 键盘可收录当前内容。分享面板里的「存到 ClipHistory」用于逐条保存。文本可以从键盘插入，图片通过目标 App 的系统粘贴复用。

- [产品规格与验收](ios-local-clipboard-spec.md)
- [iOS 工程实现](ios-local-clipboard-plan.md)

## 构建

需要 Apple 芯片 Mac、支持 Icon Composer 的 Xcode 26 或更新版本、Rust、Native Shell 0.4.0 及配套的 iOS XCFramework。Homebrew 安装的 NSH 可自动定位。使用其他安装方式时，设置 `NATIVE_SHELL_XCFRAMEWORK` 指向相同版本的框架。

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
./scripts/prepare-ios.sh all
open ClipHistory.xcodeproj
```

只构建一个平台时，传 `simulator` 或 `device`。修改 Rust 或 TSX 后重新执行准备脚本。脚本将 Rust 静态库和 Native Shell bundle 写到 `Apple/Generated`，Xcode 将它们与 Swift/UIKit 宿主及两个扩展一起构建。

真机签名用同一个 Apple 开发团队配置三个 target。在 `Apple/Configuration/Shared.xcconfig` 中设置自己的 `CLIP_HISTORY_BUNDLE_ID`，为三个 App ID 启用同一个 App Group。工程默认 App Group 是 `group.<主 App bundle ID>`。

## 验证

```sh
cargo test --manifest-path rust/Cargo.toml --locked
./scripts/prepare-ios.sh simulator
xcodebuild -project ClipHistory.xcodeproj -scheme ClipHistory \
  -configuration Debug -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath DerivedData CODE_SIGNING_ALLOWED=NO build
```

安装后在 iPhone 的「设置 → 通用 → 键盘 → 键盘」添加 ClipHistory。要测试键盘采集，开启键盘的完整访问，并在 ClipHistory 中启用键盘收录。iOS 询问跨 App 粘贴时，选择允许本次读取。首次设置后终止主 App，再在备忘录复制新文字并切到 ClipHistory 键盘。确认新条目出现、能插入，且重新打开主 App 后仍可找到。图片和分享按产品规格分别验收。

## iCloud Drive

默认在设备本地保存。主 App 使用 **iCloud Documents** 能力。真机签名前，在 Apple Developer 账号中给主 App 的 App ID 启用 iCloud，创建并关联配置中的 `CLIP_HISTORY_ICLOUD_CONTAINER`，同时保留 App Group。键盘和分享扩展继续访问本地共享数据库。

用户在设置开启后，开启同步的设备通过同一个 Apple 账户的「文件 → iCloud Drive → Clip History」读写应用目录。该目录由 iCloud Drive 管理并使用应用的系统标识。每台设备写自己的独立快照，Swift 在主 App 前台异步协调读写，由系统接续上传。Rust 合并历史、图片、集合、图标、自定义文字和删除记录。各设备独立应用自己的采集权限及历史保留规则。历史规则造成的删除会随历史同步。

红点表示正在等待同步确认或需要重试，绿点表示当前文件已获 iCloud 上传确认且已发现的远端文件已处理，灰点表示关闭。关闭停止后续同步，本机数据与已上传文件保留。测试真机上传、下载、跨设备编辑和目录图标需要正确的 provisioning profile 和同一 Apple 账户的两台设备。
