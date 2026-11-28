# ClipHistory · iPhone 与 iPad 可行性方案

本文记录初始可行性调研。开发以 [iPhone 产品规格](ios-local-clipboard-spec.md) 和 [iOS 实现方案](ios-local-clipboard-plan.md) 为准。

调研日期：2026-11-28

## Paste 功能与截图

- **iPhone 截图**展示了长按地球键后出现的系统键盘选择菜单。选中 Paste 后，键盘区域有历史列表切换入口，横向卡片可预览文本、链接和图片，底部保留空格、删除、回车。
- **iPad 截图**展示了宽屏下并排的历史和多个 Pinboards，以及长按代码片段打开菜单后，通过 Pin 子菜单选择收藏分类。
- 帮助页还介绍了完整访问引导、纯文本复制、跨应用拖放和 iPad 横竖屏。Paste 另有独立的 iPhone 帮助页，说明采集发生在打开 App 或用户从分享菜单操作时，也可从 iCloud 收到其他设备上的条目。 [Paste 键盘帮助（含两张原图）](https://pasteapp.io/help/enable-and-use-paste-keyboard) · [Paste 在 iPhone 上的工作方式](https://pasteapp.io/help/paste-on-iphone)

## Apple 平台可行性

| 功能 | 实现与边界 |
| --- | --- |
| 在其他 App 中浏览历史、收藏并插入 | **可行。** 用 Custom Keyboard Extension 和 `UIInputViewController`。点击文本、URL 或代码片段后调用 `textDocumentProxy.insertText`，在当前光标处插入纯文本。安全输入框、`phonePad` / `namePhonePad` 和禁止第三方键盘的宿主会使用系统键盘。 [键盘控制器](https://developer.apple.com/documentation/uikit/uiinputviewcontroller) · [键盘界面配置](https://developer.apple.com/documentation/uikit/configuring-a-custom-keyboard-interface) |
| 从其他 App 收集内容 | **可行，需用户触发。** 主 App 用 `UIPasteControl` 做「从剪贴板导入」。Share Extension 从 `NSItemProvider` 接收分享内容，用户可直接保存到历史或收藏夹。宿主须提供分享入口及适用的数据类型。 [UIPasteControl](https://developer.apple.com/documentation/uikit/uipastecontrol.md) · [Share Extension](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/Share.html) |
| 后台自动保存每次复制 | **不纳入产品承诺。** iOS App 进入后台后一般会被挂起，键盘扩展按系统生命周期运行。直接读取来自其他 App 的剪贴板内容还可能触发系统授权，首版采用显式导入。 [App 进入后台](https://developer.apple.com/documentation/uikit/preparing-your-ui-to-run-in-the-background) · [UIPasteControl](https://developer.apple.com/documentation/uikit/uipastecontrol.md) · [Paste 的采集说明](https://pasteapp.io/help/paste-on-iphone) |
| 关闭完整访问时浏览资料 | **有官方依据，先在签名真机验证。** 当前 UIKit 文档写明默认键盘可读取所属 App 的共享容器，写入和联网受限。方案让主 App 与 Share Extension 写入，键盘只读。Apple 审核 4.4.1 要求键盘提供输入功能、切换入口，以及无需联网或完整访问也能工作。提供可实际打字的离线字母、数字、标点布局，以及删除、空格、回车和键盘切换。 [Open Access](https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard) · [App Groups](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.application-groups.md) · [App Review Guidelines §4.4.1](https://developer.apple.com/app-store/review/guidelines/#extensions) |
| 在键盘里收藏和编辑 | **读取可行，写入取决于权限。** 首版在主 App 或分享扩展里管理收藏，键盘可打开已有收藏并插入。后续如增加键盘内收藏，可用 `RequestsOpenAccess` 申请能力并用 `hasFullAccess` 检查用户授权。 [Open Access](https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard) |
| 图片、富文本和拖放 | **按载荷和宿主验证。** 文本代理只提供纯文本插入，图片或富文本可先支持在主 App 导入、预览和复制回系统剪贴板，由用户在支持该类型的宿主中执行系统粘贴。键盘内复制及拖放各自做真机原型，记录可用权限、数据类型和接收 App。 [UIInputViewController](https://developer.apple.com/documentation/uikit/uiinputviewcontroller) · [UIKit 拖放](https://developer.apple.com/documentation/uikit/drag-and-drop) |
| iPhone 和 iPad 间同步 | **可行，放在第二阶段。** 由主 App 使用 CloudKit 私有数据库同步历史和收藏，收到更新后刷新本机键盘快照。同步结果取决于 iCloud 账号、网络和系统调度。 [CloudKit 私有数据库](https://developer.apple.com/documentation/cloudkit/ckcontainer/privateclouddatabase?changes=_9) · [CKSyncEngine](https://developer.apple.com/documentation/cloudkit/cksyncengine-5sie5) |

## Native Shell 与 Xcode 架构

- **ClipHistory 主 App，Swift/UIKit 宿主 + Native Shell TSX。** 在 Xcode 中嵌入 `NativeShell.xcframework`，用 `NshAppView.loadBundle(at:)` 加载随应用打包的界面。TSX 负责历史、搜索、收藏和设置，使用 `host.call` 与 Swift 的 `handle` 交换分页列表和编辑命令，Swift 用 `send` 通知数据更新。系统导入按钮可由宿主直接放在同一个 UIKit 界面。NSH 文档列出的 XCFramework 最低部署版本为 iOS 15，建议产品首版定为 **iOS / iPadOS 17+**，可使用 iOS 16 已提供的 `UIPasteControl`，并为第二阶段预留 `CKSyncEngine`。 [Native Shell iOS](https://nsh.dev/docs/ios/) · [原生嵌入](https://nsh.dev/docs/embedding/) · [Apple UIPasteControl](https://developer.apple.com/documentation/uikit/uipastecontrol.md)
- **ClipHistoryKeyboard，Swift/UIKit。** 首版提供「最近 / 收藏」入口、紧凑的文本列表和独立字母键盘布局。iPad 在宽度足够时并排显示分类和条目，浮动键盘使用紧凑布局。按 `needsInputModeSwitchKey` 提供切换入口，并用系统输入模式切换 API 处理地球键。NSH 文档示例覆盖 iOS 宿主 App 的 `UIView` 嵌入，Keyboard Extension 的构建和运行适配需另做原型。若后续统一使用 NSH，验证扩展安全 API 检查、归档签名、真机初始化和内存回收。 [Native Shell 原生嵌入](https://nsh.dev/docs/embedding/) · [Apple 键盘界面配置](https://developer.apple.com/documentation/uikit/configuring-a-custom-keyboard-interface)
- **ClipHistoryShare，Swift/UIKit。** 文本或 URL 分享进来后，提供「存到最近」和「存到收藏夹」，提交成功后结束分享。主 App、键盘、分享扩展使用同一个 App Group。 [Share Extension](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/Share.html) · [App Groups](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.application-groups.md)

### 本地数据流

`UIPasteControl / Share Extension → Swift 存储 → App Group 只读快照 → 键盘 → 当前输入框`

主 App 与分享扩展共享 SQLite 存储，通过事务更新条目和收藏关系。条目保存 ID、分类、正文、创建时间和去重指纹。两个写入口串行发布键盘快照，在同一个跨进程临界区内提交数据库变更、从最新已提交数据重建并原子替换快照。快照带版本和大小限制；如果进程在发布前退出，下一次写入或主 App 激活时重建。键盘在显示时重新读取，读取失败时仍可打字。首版仅把用户主动保存的内容入库，按用户设置清理历史，日志排除剪贴内容和按键。

## 开发顺序和验收

1. **先做签名真机原型。** 建三个 Xcode targets。验证关闭完整访问、断网和主 App 被关闭时，键盘仍可读取 App Group 快照。分别从主 App 和分享扩展保存条目，在备忘录和信息里切换键盘、插入中文、英文、多行代码和 URL。若只读共享在支持版本上有差异，保留基础打字，并验证把共享历史作为需完整访问的增强能力。
2. **交付本地 MVP。** 主 App 管理、搜索和手动导入文本；分享扩展保存文本和链接；键盘浏览近期和收藏、一键插入、基础打字和切换。验收 iPhone 横竖屏、iPad 分屏与浮动键盘、空历史、撤销完整访问、宿主禁用以及同时保存、删除后的刷新。
3. **扩展复用方式。** 主 App 支持图片导入与手动粘贴，试验 iPad 跨应用拖放和富文本；接入可选的 CloudKit 同步，测试离线重试、删除传播与账号切换。根据第一阶段结果决定是否加入键盘内收藏和完整访问引导。

本方案完成了文档与参考截图调研。签名真机行为、Native Shell 在键盘扩展内的兼容性和 App Store 审核仍需通过原型与实际提交验证。
