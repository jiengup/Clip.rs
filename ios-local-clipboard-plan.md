# ClipHistory iPhone 本地剪贴板历史实现方案

本文是 [iPhone 产品规格](ios-local-clipboard-spec.md) 的工程实现方案。用户已在真机验证 Paste 在主 App 退出后仍可使用键盘历史，切换到键盘时可采集最新内容。下文将这些行为作为 ClipHistory 的验收目标。

## 1. 交付范围和系统边界

首版面向 **iPhone**，工程最低部署版本暂定 **iOS 17**，最终覆盖范围由签名真机验证确定。界面沿用 Native Shell 技术选型。产品只维护一条本地剪贴板时间线，保存文本和图片，提供预览、查找、复用和删除。URL 按文本保存，代码、多行内容、中文和 Emoji 保留原样。历史在应用重启后仍可用。核心路径是在第三方 App 中复制后直接切换到 ClipHistory 键盘，读取、保存并显示当前内容，无需把主 App 切到前台。Paste 的帮助页明确列出键盘采集，并说明跨 App 粘贴授权可用于 Paste 主 App 和键盘的自动保存。ClipHistory 的读取时机、提示归属和权限组合需要签名真机验证。 [Paste iPhone 历史说明](https://pasteapp.io/help/clipboard-history-on-iphone) · [Paste 的粘贴权限说明](https://pasteapp.io/help/allow-paste-permissions-in-ios)

**「自动捕获 iPhone 上每一次复制或剪切」无法用现有公开 API 交付。** UIKit 提供的是当前通用剪贴板，可能包含多个当前条目及同一条目的多种表示。它没有供第三方读取先前版本的接口。应用在后台通常会被挂起，`changeCount` 只说明剪贴板内容发生过变化，通知也可能合并。完整访问可以扩大键盘扩展的权限，键盘的运行时机仍由系统控制。 [UIPasteboard](https://developer.apple.com/documentation/uikit/uipasteboard) · [changeCount](https://developer.apple.com/documentation/uikit/uipasteboard/changecount) · [UIKit 后台生命周期](https://developer.apple.com/documentation/uikit/preparing-your-ui-to-run-in-the-background.md) · [键盘完整访问](https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard)

例如在 Safari 复制 A，切到照片复制 B，再切到 ClipHistory 键盘。如果 A 已被 B 替换，而且此前没有通过键盘、分享或导入保存 A，应用最多能读取 B。此前保存的 A 则可从本地历史随时取回。系统剪贴板支持多个**当前**条目，所以如果一次复制产生 A 和 B 两个条目，导入应保留两条。 [UIPasteboard](https://developer.apple.com/documentation/uikit/uipasteboard)

| 用户目标 | 首版交付 |
| --- | --- |
| 尽量自动收集复制内容 | 优先实现键盘显示时自动保存当前内容。用户启用键盘采集并允许系统所需的访问后，只需在宿主 App 切到 ClipHistory 键盘。主 App 的前台导入和系统分享也能保存当前条目。 |
| 粘贴历史里任意一条文本 | 启用 ClipHistory 键盘后，在支持第三方键盘的输入框里找到条目，点一下插入。也可从主 App 复制后走目标 App 的系统粘贴。 |
| 粘贴历史里任意一张图片 | 通过主 App 或通过真机验证的键盘入口把原图写到系统剪贴板，再使用目标 App 的「粘贴」。目标编辑器须接受图片。 |
| 所有历史从头到尾都能找到 | 历史从成功保存时开始，列表可分页到最早的已保留条目。默认保留，用户可单条删除或清空。存储不足时提供清理入口并明确提示此次未保存。 |

## 2. iPhone 上的操作流程

### 保存

1. **复制后切到 ClipHistory 键盘。** 在支持第三方键盘的 App 复制文本或图片，点可编辑区域，再用地球键选 ClipHistory。启用采集并授权后，键盘将当前可读内容写入本地历史，新条目显示在列表顶部。用户可以继续点条目复用。
2. **复制后打开主 App。** 首次打开会看到系统「粘贴」按钮及简短说明。用户可以当场保存当前文本或图片。设置中的「打开时自动保存」默认关闭，由用户主动启用。启用后，返回 App 会尝试读取当前内容。系统首次询问时由用户决定是否授权。
3. **从来源直接保存。** 在照片或其他支持分享的 App 中，选择系统分享菜单里的「存到 ClipHistory」。扩展直接开始导入，全部成功后关闭，用户留在来源 App。连续处理多张图时可以分别分享，也可以在宿主提供多个条目时一次保存。
4. **不想授权自动读取时。** 主 App 内的原生 `UIPasteControl` 仍可按需导入。剪贴板为空、类型不支持或某张图片读取失败时，界面给出该次结果，保存成功的其他条目照常进入历史。 [Apple UIPasteControl](https://developer.apple.com/documentation/uikit/uipastecontrol.md) · [Apple Action Extension](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/Action.html)

### 找到和粘贴

- **主 App**使用一张按保存时间倒序的列表。工具栏有「全部 / 文本 / 图片」筛选和文本搜索。文本显示前几行，图片显示缩略图。点条目后查看全文或大图，并使用「复制」按钮。搜索通过系统输入法支持中文。
- **键盘**打开时优先显示历史，提供类型筛选、分页和一个输入模式切换按钮。历史模式下点文本即插入。点图片时，如果系统允许键盘写剪贴板，显示「图片已复制，长按输入处选择粘贴」。键盘能分页浏览整个历史。关键字搜索在主 App 内提供，使用系统输入法。
- **图片无法从键盘复制时**，在主 App 点「复制图片」，切回目标 App，在支持图片的编辑区域调出系统粘贴菜单。目标 App 若只接受文本，图片无法通过该字段粘贴。键盘没有访问宿主编辑菜单的公开能力。 [Apple 键盘文本接口](https://developer.apple.com/documentation/uikit/handling-text-interactions-in-custom-keyboards) · [Custom Keyboard 指南](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/CustomKeyboard.html)

## 3. Xcode 工程与 UI 分工

| 目标 | 负责 |
| --- | --- |
| `ClipHistory` | Swift/UIKit 宿主启动并嵌入 `NshAppView`。Native Shell TSX 实现历史列表、筛选、搜索、详情和设置。Swift 接管系统粘贴控件、场景生命周期、存储与系统剪贴板。 |
| `ClipHistorySaveAction` | Swift/UIKit Action Extension。通过 `NSExtensionContext` 获取 `NSItemProvider`，校验来源载荷并保存，提交成功后完成扩展请求。向分享面板注册文本、URL 和图片类型。点动作后直接保存，全成功时结束请求。 |
| `ClipHistoryKeyboard` | Swift/UIKit Custom Keyboard Extension，入口是 `UIInputViewController`，开启完整访问时可以把读到的新内容写入共享历史，关闭时尝试只读历史并保留基础打字。提供历史列表、文字插入、图片复制及基础字母、数字和标点输入。根据 `needsInputModeSwitchKey` 决定是否显示键盘切换按钮。 |
| 共享 Swift 模块 | 定义条目、读取分页、导入规范化和剪贴板导出逻辑。三个 target 配置同一 App Group，扩展使用支持 extension-safe API 的构建配置。 |

Native Shell 在主 App 加载随包发布的 TSX bundle。Swift 使用 `NshAppView.handle` 处理 `history.list`、`history.copy`、`history.delete` 和设置读取等窄接口，用 `send` 通知列表刷新。列表接口返回 ID、摘要、类型、时间和分页游标。图片行通过注册的 UIKit 原生视图按 ID 取缩略图，避免把原图或成组缩略图编码进 JS 桥接消息。采用 UIKit 键盘，是因为扩展的生命周期、内存和 API 范围需要单独控制。 [Native Shell iOS 嵌入与 Swift 接口](https://nsh.dev/docs/ios/) · [创建自定义键盘](https://developer.apple.com/documentation/uikit/creating-a-custom-keyboard) · [App Groups 与扩展共享](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/ExtensionScenarios.html)

### 工程结构和构建

```text
ClipHistory.xcodeproj
App/                 UIKit 宿主、系统粘贴控件和 NSH 桥接
UI/                  Native Shell TSX、主题、历史页面和设置页面
Keyboard/            键盘扩展、历史视图、基础键位
SaveAction/          分享面板动作、导入进度和结果
ClipboardCore/       Swift 导入、SQLite、图片和系统剪贴板导出
Tests/               存储与导入测试、跨 target 验收夹具
```

Xcode 主 target 打包两个扩展和 NSH 资源，三个 target 使用独立 bundle ID，用同一开发团队签名并启用同一个 App Group。NSH 仅由主 App 链接。用 `nsh build App.tsx --release --out <资源目录>` 生成 UI bundle，再把输出目录作为 Xcode 资源加入主 target，由 `NshAppView.loadBundle(at:)` 加载。主 App 和扩展通过各自的 native 入口启动。发布包使用随包资源，应用功能可以全程离线。 [Native Shell iOS 打包](https://nsh.dev/docs/ios/#ship-a-bundle-with-the-app) · [Apple 扩展共享代码](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/ExtensionScenarios.html)

### JS 与 Swift 的接口

| 调用 | 输入和返回 |
| --- | --- |
| `history.list` | 接收类型、查询词和游标。返回条目摘要、下一页游标和数据版本。 |
| `history.detail` | 接收条目 ID。返回类型、时间、文本正文或图片尺寸。原图通过原生视图按 ID 加载。 |
| `history.copy` | 接收条目 ID 和可选输出格式。返回已复制或可解释的失败状态。 |
| `history.delete` / `history.clear` | 更新存储并返回新版本。清空前的确认由界面执行。 |
| `settings.read` / `settings.update` | 读取或修改采集设置。权限信息只反映应用可验证的状态。 |
| `history.changed` | Swift 在提交后发送版本号。TSX 拒绝迟到的旧查询结果，保留当前筛选。 |

## 4. 采集管线

### 4.1 键盘显示时捕获当前剪贴板

1. 在键盘进入可见状态时刷新历史。原型从 `UIInputViewController` 的 `viewDidAppear` 接入，验证冷启动、从别的键盘切回和同一实例重复显示是否都触发。若键盘保持可见，可把收到的剪贴板变更通知当作补充信号。键盘历史区域保留「保存当前剪贴板」入口，覆盖可见期间通知未送达等情况。隐藏后停止触发新读取。
2. 用户开启键盘内自动保存，且系统允许扩展读取时，通过 `UIPasteboard.general.itemProviders` 取当前批次。原型分别验证 `hasFullAccess` 和「从其他 App 粘贴」的询问、允许、拒绝状态。完整访问是键盘沙箱设置，跨 App 粘贴是系统数据访问控制。发生提示或读取失败时保持现有列表可用，不反复触发自动读取。原型也验证键盘内使用原生 `UIPasteControl` 作为主动读取入口，未通过时使用主 App 或分享入口。
3. 键盘复用共享 Swift 导入模块，处理文本与图片。进程可写 App Group 时，短事务提交条目和数据，成功后在键盘顶部显示。读取和图像处理受扩展内存与生命周期约束，优先使用文件表示并处理单张图片。原型验证切走键盘、宿主切换和主 App 被终止时的行为，保存失败时按真实结果反馈。
4. 关闭完整访问时仍可输入、切换键盘，并在系统允许读取共享历史的设备上插入旧文本。开启完整访问的键盘也只使用本地剪贴板和 App Group。每次唤出键盘读的是当下内容，连续复制 A、B 后才唤出键盘时，被覆盖的 A 无法补录。 [Apple 创建自定义键盘](https://developer.apple.com/documentation/uikit/creating-a-custom-keyboard) · [键盘完整访问](https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard) · [键盘与 UIPasteboard](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/CustomKeyboard.html) · [Paste 粘贴权限说明](https://pasteapp.io/help/allow-paste-permissions-in-ios)

### 4.2 主 App 与分享入口

- **手动导入**由 `UIPasteControl` 将 `NSItemProvider` 交给原生接收视图的 `paste(itemProviders:)`。配置接受文本、URL 和图片。原生控件承接用户操作，系统按显式粘贴处理。 [UIPasteControl](https://developer.apple.com/documentation/uikit/uipastecontrol.md) · [paste(itemProviders:)](https://developer.apple.com/documentation/uikit/uipasteconfigurationsupporting/paste(itemproviders:))
- **自动导入**在 `sceneDidBecomeActive` 检查。可用的 `changeCount` 和前台变更通知只用来决定是否发起一次新的读取。首次启动时即使计数为零仍可检查当前剪贴板，同一进程中成功处理的版本跳过重复读。单次读取取得同一批 providers 并固定后再异步处理。若读取前后的计数变化，只能重新取得当前有效内容。这个计数会在设备重启时重置，因此数据库禁止把它当作全局事件 ID。程序化访问可能触发系统授权提示。读取未返回可用数据时，保留手动入口。若频繁返回空或失败，暂停自动读取，用户可在设置中重新尝试。界面根据实际读取结果反馈，避免把空剪贴板误报为拒绝授权。 [changeCount](https://developer.apple.com/documentation/uikit/uipasteboard/changecount) · [Apple UIPasteControl](https://developer.apple.com/documentation/uikit/uipastecontrol.md)
- **系统分享**按原有顺序遍历输入的 attachments，将同样的 provider 解码逻辑跑一遍。支持部分成功，单次提交记录实际保存数量。分享动作从 `extensionContext.inputItems` 获取内容，等待落盘提交后再调用 `completeRequest`。 [Apple Action Extension](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/Action.html)

### 4.3 解码与去重

1. 为本次导入生成批次 ID，按 provider 顺序处理。来自同一 provider 的多个表示优先视为同一条内容。图片优先选择供应方公开的具体图像类型，有真实图片时保留图片，只有 URL 或文字时保存文本。复制 HTML 或富文本且提供纯文本表示时采用纯文本。一次操作中的多个独立 providers 分别入库。
2. 文本以 UTF-8 保存，保留空格和换行。图片优先用 `loadFileRepresentation`，须在系统回调结束前复制到自己的临时文件。检测真实格式，记录类型、尺寸和字节数，保留取得的原始编码数据。UIKit 只提供 `UIImage` 时才编码成兼容格式。使用 Image I/O 生成缩略图，预览按视图尺寸解码且保留方向，避免历史列表解码整组原图。 [NSItemProvider](https://developer.apple.com/documentation/foundation/nsitemprovider) · [临时文件生命周期](https://developer.apple.com/documentation/foundation/nsitemprovider/loadfilerepresentation(fortypeidentifier:completionhandler:)) · [Image I/O 缩略图](https://developer.apple.com/documentation/imageio/cgimagesourcecreatethumbnailatindex(_:_:_:))
3. 历史按**可观测到的导入事件**建行，正文和图片可按精确内容哈希复用物理存储。重复处理同一个批次通过批次 ID 加序号保证幂等。若同一当前剪贴板在进程重启后被重新读到，自动导入可合并与最近一批相同的内容，避免每次打开重复录入。主 App 和键盘自动捕获同一批内容时，在数据库事务内比较最近的自动导入批次指纹后决定是否合并，避免两端重复入库。用户明确保存时照常入库。应用自己从历史发起的剪贴板写入通过会话内版本记录识别。跨进程的自身写入可携带一个本地表示标记，须在真机确认该标记不会影响目标 App 粘贴，未通过时使用相同内容的自动去重规则。
4. 成功存储后才把版本标为已处理。部分失败时可以重试本批失败的条目，并继续沿用原批次 ID，避免已提交条目重复入库。若来源已无法读取，提示重新复制或分享。每个入口只保留一个正在执行的自动导入。键盘隐藏后取消还未开始的读取，已进入提交的短事务以落盘结果作为最终结果。保存时间表示本 App 取得内容的时间，界面使用「保存于」，因为剪贴板接口没有提供第三方原始复制时间。

### 4.4 结果与权限

| 条件 | 自动采集 | 用户可执行 |
| --- | --- | --- |
| 功能开启、扩展可读剪贴板且可写 App Group | 键盘可见时读取并保存当前批次 | 复用历史和主动保存。 |
| 键盘完整访问关闭 | 停止键盘自动保存 | 基础输入和切换，旧历史读取以真机结果为准。主 App 与分享动作正常使用。 |
| 系统跨 App 粘贴询问或读取失败 | 保留现有界面，等待本次系统结果 | 可尝试主动保存。键盘内控件不可用时从主 App 或分享保存。 |
| 剪贴板为空或类型不支持 | 结束本次采集 | 已存历史照常浏览。主动保存时才显示无内容或不支持的状态。 |
| 写入失败或仅部分保存 | 仅展示实际提交的条目 | 提示重试失败条目，磁盘不足时提供清理入口。 |

## 5. 存储、分页和资源控制

App Group 内优先使用一个 SQLite 数据库，主 App、分享动作和获得完整访问的键盘都可写入。未开启完整访问的键盘以只读连接查询。首轮原型先验证 WAL 模式的冷启动和并发读取，覆盖只读键盘因缺少 sidecar 文件而无法打开的情况。`-wal` 和 `-shm` 的创建、保留和访问权限由写入方负责验证。若真机允许读取 App Group 文件但无法可靠只读打开 WAL，改由写入方在成功提交后发布原子替换的只读索引和内容文件，索引覆盖全部历史并以版本刷新。共享存储统一以短事务写入，跨进程写入冲突有限重试。写入端切到后台或结束分享会话时关闭自己的事务和游标。若采用索引回退路径，索引发布按数据库版本顺序串行，启动时补发尚未发布的版本。 [SQLite WAL 只读条件](https://sqlite.org/wal.html#read_only_databases) · [Apple Open Access](https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard?changes=_7)

| 表 | 核心字段 |
| --- | --- |
| `clip_event` | `id`、`saved_at`、`kind`、`entry_point`、`batch_id`、`ordinal`、`payload_id`。用递增的整数 ID 表示入库顺序，批次和序号设唯一约束。 |
| `clip_payload` | `id`、`content_hash`、`uti`、`size_bytes`、`width`、`height`、`text_body`。按类型读取，区分普通文本与图片数据。 |
| `clip_image` | `payload_id`、`original_blob`、`thumbnail_blob`。历史列表查询不读取原图列，复用图片时按 ID 单独加载。 |

- 列表按递减的 `id` 使用游标分页，原型先用每页 30 条。键盘打开和返回历史列表时刷新，记录过期或已删除则提示刷新。缩略图按可见范围延迟加载，图片入库、解码和搜索使用后台队列。
- 图片按实际大小限制同时读入量，逐张处理多图，键盘复制只读取用户选择的一张。键盘可用内存上限用签名版实测确定。超出键盘实测安全范围的原图仍可从主 App 复制。
- 删除条目时，在同一事务里移除已经无引用的载荷。默认保留历史，提供单条删除、查看存储占用和清空。磁盘不足时保留现有历史并提示新导入失败。
- 对数据库、sidecar 文件和临时目录使用 iOS Data Protection，用 `isExcludedFromBackup` 标记历史目录并检查文件替换后的属性。界面说明历史保存在本机，卸载后无法通过本 App 恢复。系统锁定导致暂时不可读时，键盘仍能打字。只有用户明确点「复制」时才写系统剪贴板，并启用 `localOnly`。日志只记录状态和耗时，排除原文、图片及按键。 [Apple 文件 Data Protection](https://developer.apple.com/documentation/uikit/encrypting-your-app-s-files) · [备份排除属性](https://developer.apple.com/documentation/foundation/urlresourcekey/isexcludedfrombackupkey) · [UIPasteboard 的 localOnly](https://developer.apple.com/documentation/uikit/uipasteboard/optionskey/localonly)

### 跨进程一致性

- SQLite 用事务同时提交正文或图片、历史记录及版本号。图像读取、校验和缩略图生成放在事务外。大图优先暂存为文件，通过有界读入或 SQLite 增量 BLOB 完成落盘。提交前取消时清理临时文件。
- 应用层维护递增的历史版本。键盘显示、主 App 回到前台时重新读取版本。存储不可用时展示可用的基础界面，旧内存条目在复用前按 ID 重新查询。
- 清空历史时递增清空代数。在清空前启动的批次写入前核对代数，旧批次取消。清空后用户重新触发采集时可以保存剪贴板里的当前内容。数据库迁移使用写端事务，扩展遇到暂不可用的版本时可以稍后重试。
- 以原始 UTF-8 字节或实际图片数据加类型计算载荷哈希。对历史事件按批次 ID 和顺序号判定重试。真实重复复制与同一内容的重复观察有时无法区分。自动路径合并最近相同批次，显式分享允许再次保存。

## 6. 文字和图片的导出

### 文字

键盘读取选中条目的正文，调用 `textDocumentProxy.insertText`。使用当前输入点，保留多行和 Unicode。第三方宿主可对长度、换行或字符施加自己的输入规则。用户从主 App 复制时用系统剪贴板写入纯文本，也可在键盘被系统替换的场景走系统粘贴。 [Apple 键盘文本插入](https://developer.apple.com/documentation/uikit/handling-text-interactions-in-custom-keyboards)

### 图片

1. **主 App 是确定的交付路径。** 按 ID 读取选中图片的原始字节及 UTType，用 `UIPasteboard.general.setItems(_:options:)` 写入一个图片条目并设 `.localOnly: true`。先验证 PNG、JPEG、HEIC。需兼容旧的接收编辑器时，在主 App 提供「复制为 PNG」的处理。PNG 保留透明通道，原图仍保存在历史中。
2. **键盘提供原地复制，以上架前的真机验证作为发布条件。** 归档键盘指南把 `UIPasteboard` 列在开启完整访问后的能力里，当前键盘文档单独说明 App Group 与网络权限。以需要完整访问作为设计前提，用 `RequestsOpenAccess` 声明可选能力，并验证 `hasFullAccess`、写入以及目标 App 读取这三步。关闭后仍可打字、切换和使用真机验证通过的只读历史。若只读 App Group 也不可用，主 App 仍支持全类型复制，键盘只提供系统允许的功能。
3. **区分「已复制」和「已粘贴」。** Swift 完成剪贴板写入后反馈「图片已复制」，由目标 App 的系统粘贴入口完成插入。键盘没有通用的公开 API 把图片直接插入宿主，也没有公开 API 能验证目标 App 已经完成粘贴。切换宿主或被系统回收后，先验证已写入的数据仍可粘贴，才发布键盘图片功能。 [UIPasteboard](https://developer.apple.com/documentation/uikit/uipasteboard) · [Apple 归档键盘权限说明](https://developer.apple.com/library/archive/documentation/General/Conceptual/ExtensibilityPG/CustomKeyboard.html) · [Apple 当前完整访问文档](https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard?changes=_7) · [审核规则 4.4.1](https://developer.apple.com/app-store/review/guidelines/#extensions)

## 7. 开发顺序与验收

| 阶段 | 任务与通过条件 |
| --- | --- |
| 1. 签名真机原型 | 已完成首次设置后终止主 App。在备忘录复制一段全新文字，直接切键盘，验证读取、落盘、显示和插入。接着用图片重复。覆盖完整访问开／关和系统粘贴权限的询问／允许／拒绝，记录共享库读取、写入及图像粘贴结果。 |
| 2. 本地历史 | 实现共享存储、去重、导入和时间线。验证跨重启保留、连续保存、多条 provider、文本与图片混合、键盘、分享动作与主 App 并发保存、保存过程中断、空剪贴板和磁盘不足。 |
| 3. 复用路径 | 接入键盘和主 App 的复制。用中文、Emoji、多行文字、长文本、PNG 透明图、JPEG 和 HEIC 逐项验证。检查较早条目和图片能从主 App 检索并复制。支持第三方键盘的宿主内，验证历史文本一键插入。选择备忘录、信息和一个安装的第三方 App 做测试矩阵，分别记录哪些输入区域接受图片。 |
| 4. iPhone 发布验证 | 覆盖支持范围内的最早和当前 iOS 版本、窄屏设备和 Face ID 设备。测试横竖屏、深浅模式、VoiceOver、地球键切换、关闭授权、宿主禁用、内存压力和大图。审核说明演示键盘在离线及关闭完整访问时如何使用。 |

最关键的三条真机用例：

1. 终止主 App 并断网，在宿主 App 复制 A 后切到键盘。确认 A 自动出现在顶部、可以插入，随后打开主 App 检查 A 已入库。再用图片验证同一流程。
2. 在宿主连续复制两条从未保存过的 A 和 B，之后再唤出键盘，只出现当前可读的 B。每次复制后分别唤出键盘捕获时，A 和 B 都应可从历史找到。完整访问关闭及跨 App 粘贴被拒绝时，分别验证既有历史、打字、切换键盘和手动保存的实际表现。
3. 生成大量历史后挑选最早的文字和图片。文本必须能从主 App 复制，键盘启用了历史读取时也能找到并插入。图片必须能从主 App 复制且在已验证支持该格式的编辑器里粘贴。列表滚动期间仅预览缩略图。

### 开发交付物与发布条件

1. **能力样机**。单独的 UIKit 样机验证 C1、C2、C4、C5，记录机型、系统版本、权限设置、宿主与实际结果。键盘主流程须在不启动主 App 的情况下完成保存和文本插入。图片键盘内导出只有真机通过后才启用；主 App 图片复制与宿主系统粘贴走独立验收。
2. **可安装的本地 MVP**。实现签名工程、两个扩展、NSH 界面和共享存储。用自动化覆盖混合 provider、批次重试、并发提交、清空期间导入和分页。用 iPhone 覆盖权限撤销和重新授权、大小图、横竖屏及多个宿主。
3. **发布候选版**。在 TestFlight 走完产品规格 C1–C7，记录每个有差异的宿主。用 Instruments 检查键盘首次显示、长列表和大图内存，处理扩展被杀或进入空白界面的回归。审核备注提供添加键盘步骤、权限用途和可重复的文字与图片操作。 [Apple App Store 审核规则](https://developer.apple.com/app-store/review/guidelines/#extensions)

本方案依据公开文档与 Paste 真机观察制定，尚未运行 ClipHistory 签名真机原型。需要最早确认的行为是键盘可见时在主 App 未运行的情况下读取并写入新条目、关闭完整访问后的历史只读能力、系统授权表现和宿主对图片粘贴的支持。
