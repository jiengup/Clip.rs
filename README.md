# Clip History

Clip History 保存 iPhone 上的文字和图片剪贴板历史。切到 Clip History 键盘可收录当前剪贴板，也可在系统分享面板逐条保存。键盘可直接插入文字。图片通过目标 App 的系统粘贴复用。

- [产品规格与验收](ios-local-clipboard-spec.md)
- [iOS 工程设计](ios-local-clipboard-plan.md)

## 模拟器

需要 Apple 芯片 Mac、Xcode 26 或更新版本、Rust 和 Python 3。主 App 由 Cargo 构建，Native Shell 直接挂载 Rust 页面。原生控件、键盘和分享扩展通过 Rust 调用 UIKit。

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
./scripts/run-rust-ios.sh <Simulator-UDID>
```

脚本安装 **Clip History Rust**，使用独立的 App ID 和 App Group，便于与原版对照。测试键盘时在系统设置添加「Clip History Rust」并启用完整访问。系统分享动作叫「存到 Clip History Rust」。

## iPhone 打包

```sh
./scripts/prepare-rust-ios.sh device
```

此命令生成 `DerivedData/ClipHistoryDevice.app` 和主 App、扩展的 entitlement 文件。三个可执行文件都由 Cargo 构建，应用图标由 Xcode 的资产编译器生成。可用 `CLIP_HISTORY_BUNDLE_ID` 和 `CLIP_HISTORY_ICLOUD_CONTAINER` 指定 Apple 开发者账户中已配置的标识，默认沿用原版的标识。安装到真机前，需为主 App、键盘和分享扩展分别配置同一开发团队的签名和 provisioning profile，并为三者启用同一个 App Group。

仓库里的 `UI/`、`ClipHistory.xcodeproj` 和 Swift 源码留作旧版本的对照。当前安装包直接运行 Rust 根组件，无需构建 TypeScript 或链接 JavaScript 运行时。

## 验证

```sh
cargo test --manifest-path rust/Cargo.toml --locked
cargo test --manifest-path RustApp/Cargo.toml --locked
```

在另一个 App 复制新文字，退出 Clip History 主 App，再切换到 Clip History 键盘。开启收录和访问权限后确认新条目出现，且点击卡片可以插入文字。用系统分享动作保存一段文字或图片，重新打开主 App 后检查它是否出现在历史中。

## iCloud Drive

主 App 通过 iCloud Documents 同步。签名前将 iCloud 容器关联到主 App 的 App ID。打开设置中的 iCloud 存储后，每台设备把自己的独立快照写入 iCloud Drive 的 Clip History 目录。Rust 合并历史、图片、集合、图标、常用文字和删除记录。

红点表示正在等待同步确认或需要重试，绿点表示已获上传确认并处理了已发现的远端文件，灰点表示关闭。关闭后，本机数据和已上传的文件保留。使用同一 Apple 账户和已签名的两台设备验收上传、下载、跨设备编辑与目录图标。
