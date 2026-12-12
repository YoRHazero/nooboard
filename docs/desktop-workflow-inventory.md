# nooboard-desktop 业务流程与资源生命周期盘点

基线为提交 `600a3a5`。入口取自真实桌面宿主注册的命令、WebView 协议、原生回调和常驻任务。沿调用链追到实际持有状态的 crate，再用测试代码核对。下文的“测试”指已有用例及其断言，本轮未运行测试或做实机验收。[宿主装配](../apps/desktop/src-tauri/src/app/bootstrap.rs) · [协议 schema](../apps/desktop/ipc/schema.json) · [仓库测试说明](testing.md)

## 一、顶层流程

| 编号 | 流程 | 一次实例如何识别 | 谁持有状态，何时结束 |
|---|---|---|---|
| 01 | 桌面启动、退出和后端释放 | 进程中的一个 Runtime，一次 Core 启动的 session，一次退出的 Ticket | Backend 持有 Running 和 AppService。ExitControl 持有退出阶段和代次。退出尝试可取消或失败，成功关闭后才取走后端所有者。 |
| 02 | 主窗口、托盘、导航和宿主偏好 | 主窗口 `main`，最多一条待确认的导航 ID，一份已保存偏好 | WindowService、TrayService、PreferenceService 分别写自己的状态。导航被确认或取代，显示资源随宿主释放，偏好跨启动保留。 |
| 03 | 后台检查更新、安装和重启 | 一个 Updater，一个待装包及其版本，一次安装操作 | Updater 持有操作锁、已验证包和可见状态。成功安装交给 Lifecycle 重启，失败可保留包再试。 |
| 04 | WebView 连接、订阅和快照恢复 | WebView 订阅 UUID 和双方各自的 generation，Core session 内的 revision，独立的 host revision | 宿主 Subscriptions 管理消息泵。前端 BackendSubscription 管理连接，SnapshotProjection 写 Query 缓存。替换、断开或 dispose 释放相应资源。 |
| 05 | 同步配置的保存与生效 | 一份 Core 配置文档的 revision，单设备用 noobId | 配置 actor 串行持久化，devices 和 clipboard 各自追赶生效版本。请求成功、运行时生效和重启后生效有各自的判据。 |
| 06 | 发现设备、配对、维持可信连接和解除配对 | nearby/信任记录用 noobId，交互用 PairingId，在线连接另有 generation | devices actor 管理当前交互，network 管理发现、协议会话和连接，配置仓库保存信任。发现撤回、配对结束、连接断开和删除信任是四个不同的结束点。 |
| 07 | 观察和写入系统剪贴板、决定自动发送 | 当前剪贴板服务内的 revision 和 origin，每个目标设备有自己的自动发送基线 | 原生服务生产观察值，Core clipboard actor 串行应用写入、更新当前值和基线。观察值被新 revision 替换，发送资格随路由变化重建。 |
| 08 | 跨设备内容交付 | 一次提交的 MessageId（session、sequence），每目标另有方向和 peer，接收决策用 IncomingId | network 管队列、worker、回执及文件，Core clipboard 管业务操作和应用结果。每个目标独立终结，已发布文件可继续存在。 |
| 09 | 文本历史的记录、查询、回写和保留 | 持久行 HistoryId，分页用 Core session、文本筛选、来源和 offset | history actor 和 Storage 管历史行及 revision。Query 管页面。行因删除、清空或保留策略消失，查询另有取消和失效周期。 |
| 10 | 终端配置、凭据和运行参数 | 带类型的配置 ID，SSH 认证版本，启动前引用登记的 ticket | Core terminal coordinator 持有 Catalog、References，经 repository 和 identity 读写。配置可跨多次运行，删除受引用约束。 |
| 11 | 终端、命令、隧道的启动、执行和停止 | 带类型的 RunId，DependencyRunId，认证交互另有 PromptId | Core 冻结启动计划，terminal Manager 持有运行条目、依赖、子任务、停止等待者和配置租约。worker 和应收尾的子资源结束才释放条目。 |
| 12 | WebView 启动或附着终端、接收输出和释放租约 | WebView owner、输出 subscription、宿主内部 serial，返回的 run kind/id，帧 sequence 和字节 offset | TerminalIo 管输出槽和 ACK，TerminalStreams 管 pending、buffer 和选中意图，terminal 提供回放。租约、输出 EOF 和运行结束可以先后发生。 |
| 13 | SSH 终端上的远程目录操作和 SFTP 文件任务 | 父 TerminalRunId，短操作内部序号，长操作 FileOperationRunId | Manager 登记 shorts/files，worker 持有连接和临时文件。前端按 session/run/path 缓存目录。操作完成后释放，父会话停止须等待子操作收尾。 |
| 14 | 交付活动、信箱分组和动画呈现 | Core session 内的活动 sequence，关联 MessageId 或 content task，信箱保留活动 ID | Core 生成活动，ActivityCues 维护水位，Mailbox 和 Playback 管分组与演出。确认分组、播放完成、会话重置和实际交付结果各有自己的事件。 |

## 二、值得细分的位置和依据

### 01–04　宿主和 WebView

**01　启动所有权与退出尝试。** setup 后台启动和 `connect` 都可进入 `ensure_started`，同一把写锁串行检查、清理失效实例和登记新所有者。启动可失败，下次 connect 可再试。用户菜单或托盘退出进入 Asking，按待处理内容行及文本发送数决定是否询问。该计数没有统计 PTY、隧道和 SFTP。取消回 Idle，OS 的 ExitRequested 可取代仍在等待的确认。Closing 阶段拦截新请求，旧 ticket 的确认或清理结果不能结束新一轮退出。关闭失败保留 Running 并回 Idle。成功才标记 Finished 并退出。更新安装也可取得 Closing。应细分“退出决定”和“履行资源释放”，前者有代次，后者要等待真实服务。[退出控制](../apps/desktop/src-tauri/src/features/lifecycle/domain.rs) · [退出用例和竞态测试](../apps/desktop/src-tauri/src/features/lifecycle/application.rs) · [所有者、计数及释放](../apps/desktop/src-tauri/src/app/adapters/core.rs)

Core 的显式 shutdown 先尝试取得终端所有者并关闭终端，再通知 supervisor 停止。supervisor 排空业务任务，等待终端收尾，关闭 network，再排空配置/历史，最后关闭 clipboard、storage、identity。后台任务异常也能触发收尾。终端清理未确认时，drain 会保留依赖继续等待。桌面 Runtime 另持投影、托盘监听、启动和更新等 task handles，Drop 时清输出槽并 abort 所跟踪的任务。测试分别验证待完成的剪贴板应用及历史写入、终端关闭失败后所有者可重试。[Core API](../crates/core/src/api.rs) · [supervisor](../crates/core/src/app/supervisor.rs) · [终端服务所有者](../crates/core/src/features/terminal/application/service.rs) · [宿主后台任务](../apps/desktop/src-tauri/src/app/runtime.rs) · [排空测试](../crates/core/src/tests/lifecycle.rs) · [重试测试](../crates/core/src/tests/terminal.rs)

**02　窗口与导航、托盘投影、偏好写入。** CloseRequested 仅在支持且可用的托盘、启用相应偏好、未退出且 hide 成功时阻止关窗。show(page) 先登记导航，再尝试显示。原生操作失败时，待办导航和可见性可能不同步。新导航覆盖旧导航，只有匹配 ID 的 ACK 清除待办。托盘监听后端状态和 Core 快照，更新暂停、连接数、待传数等摘要。宿主投影还观察偏好、窗口和更新状态。后台观察与同步发布都在写投影时读取最新来源。[原生事件](../apps/desktop/src-tauri/src/app/events.rs) · [窗口用例与过期 ACK 测试](../apps/desktop/src-tauri/src/features/window/application.rs) · [托盘展示](../apps/desktop/src-tauri/src/features/tray/application.rs) · [投影任务](../apps/desktop/src-tauri/src/app/runtime.rs)

宿主偏好先保存再发布。旧语言只在尚未保存语言时导入，平台不支持的关闭到托盘请求会返回错误。前端外观另存 localStorage，语言写入串行，locale 查询和异步结果按代次处理，dispose 解除监听。将偏好与窗口分开能看出“保存成功”“桌面语言已应用”和“窗口已隐藏”分别由谁确认。[宿主偏好](../apps/desktop/src-tauri/src/features/preferences/application.rs) · [迁移和重启测试](../apps/desktop/src-tauri/src/features/preferences/adapters.rs) · [前端偏好及代次](../apps/desktop/src/features/settings/preferences.ts) · [偏好测试](../apps/desktop/src/features/settings/preferences.test.ts)

**03　包的生命周期与进程重启。** 发布构建启用后台检查，启动立即检查，随后每 6 小时检查。Linux 适配器要求 AppImage。检查和下载各有超时。检查无更新、下载失败或验证失败均不发布可安装状态。已缓存包或操作锁被占用可跳过检查。安装从 pending 取包并标记 installing，WebView 断开后宿主仍持有安装任务。后端关闭失败则跳过安装。已关闭后安装失败则尝试恢复后端，Updater 将包放回 pending。成功路径交给平台重启。测试用替身覆盖验签下载完成前不可装、排他和失败恢复。[更新循环及测试](../apps/desktop/src-tauri/src/features/update/application.rs) · [平台适配](../apps/desktop/src-tauri/src/features/update/adapters.rs) · [安装与重启用例及测试](../apps/desktop/src-tauri/src/features/lifecycle/application.rs) · [前端安装测试](../apps/desktop/src/features/update/queries/useInstallUpdateMutation.test.ts)

**04　连接登记、消息泵、前端投影。** begin 先更新 desired 和代次，attach 再用 ticket 安装 active、替换旧泵并激活终端 owner。过期 attach 或旧 disconnect 不能清除新订阅。初始 Connection 同时带 host 和 backend 快照。后续可先到帧再到 connect 回复。隐藏窗口时泵仍消费后端变化，恢复可见时送 recovered。终端结束有独立通道分支。backend watch 关闭可发 stopped，宿主 watch 关闭或传送失败可直接退泵。前端保留离线上次快照，重连或 pagehide 使旧代次失效。同 session 比较完整宽度 revision，host 独立排序。查询可取消或失效。迟到 IPC 回复还要核对代次和 session。订阅释放后 Core 仍由 01 持有。[宿主登记与测试](../apps/desktop/src-tauri/src/ipc/subscription.rs) · [前端连接](../apps/desktop/src/app/backend-subscription.ts) · [投影](../apps/desktop/src/app/snapshot-projection.ts) · [乱序、断线和 dispose 测试](../apps/desktop/src/app/backend-subscription.test.ts) · [版本和恢复测试](../apps/desktop/src/app/snapshot-projection.test.ts)

### 05–09　设备、剪贴板和持久数据

**05　提交与实际应用。** settings/local/peer 补丁在宿主合并，Core 配置 actor 根据最新文档处理变更、校验并保存，再递增版本、发布。持久化失败不发布新值。正常消费时会跳过已失去回复接收者的排队请求，关闭时排空已接收工作。devices 负责信任和发现，clipboard 负责暂停、接收和自动路由。快照中的 effective revision 取二者较小值。设备名、监听地址或配对监听地址与启动值不同会标记 restartRequired。应分别审查补丁合并、持久化和运行时应用，三者有不同的并发和失败语义。[IPC 补丁](../apps/desktop/src-tauri/src/ipc/routes/settings.rs) · [配置 actor](../crates/core/src/configuration/application/runtime.rs) · [生效版本与重启判据](../crates/core/src/app/snapshot/assemble.rs) · [并发、拒写和迁移测试](../crates/core/src/tests/configuration.rs)

**06　设备的三个生命周期。**

- **发现和地址。** 启动应用配置、手动刷新、mDNS 发布或撤回、5 秒设备 tick 推进 nearby 和本机接口。mDNS 服务实例撤回会移除相应发现信息。发现失败记录 onboarding 错误，后续搜索可重试，也可按地址发起配对。附近条目本身不授予信任。[设备 actor](../crates/core/src/features/devices/application/runtime.rs) · [mDNS 及可选组播测试](../crates/network/src/discovery/mdns.rs)
- **配对及信任提交。** 手动地址/预期身份或远端 offer 开始，以 PairingId 串起同意、显示或输入码、校验、Saving 和完成/失败。已有活动交互会拒绝竞争请求。错误码可有限次重输，取消、超时、断线及预期身份冲突走失败路径。Verified 后先保存，再告知 network 是否可激活。dismiss 活跃配对会取消，清除成功提示不撤销信任。关闭会取消未终结会话。网络登记回收后，迟来的保存请求也有单测。[配对提交](../crates/core/src/features/devices/application/pairing.rs) · [网络会话登记与回收测试](../crates/network/src/pairing/runtime.rs) · [双端配对与持久化失败测试](../crates/network/tests/service.rs) · [Core 成功后 dismiss 测试](../crates/core/src/tests/workflows.rs)
- **可信设备及在线连接。** 保存的 noobId、证书和设备设置跨启动存在。拨号、入站握手、发现的地址变化、会话断开会改变连接代次、在线与接收状态。重连可换地址并保留同一身份。对端解除配对产生通知，本地 unpair 删除配置并撤销 network 信任。已认证的对端名称才可更新持久名称。该边界同时服务 07 的自动发送资格和 08 的交付路由。[连接 actor](../crates/network/src/connections/runtime.rs) · [重连测试](../crates/network/src/connections/tests.rs) · [在线解除配对集成测试](../crates/network/tests/service.rs)

**07　观察值、按设备的自动发送资格、异步预览。** 原生观察值区分 External/Application、文本/图像/文件、空值和跳过原因。Core 丢弃已处理 revision。外部文本可记历史，并仅向满足策略且超过该目标基线的设备自动发送。恢复同步、新目标上线或启用 auto-send 需要建立基线。远端应用、历史回写和复制已收文件统一经过 apply，先观察当前内容，再执行原生写入，避免应用自身写入回传。预览任务保留输入 revision，只给仍为当前的图像发布缩略图。服务不可用记 fault，停止触发收尾，关闭会等待已启动预览并拒绝排队接收工作。[观察与发送判据](../crates/core/src/features/clipboard/application/observe.rs) · [基线、预览及健康监听](../crates/core/src/features/clipboard/application/runtime.rs) · [统一写入](../crates/core/src/features/clipboard/application/apply.rs) · [无回声和恢复不重放测试](../crates/core/src/tests/workflows.rs) · [原生剪贴板测试](../crates/clipboard/tests/native.rs)

**08　提交、每目标交付、接收应用和文件所有权。**

- 手动读当前剪贴板、原生选择文件或 07 的外部文本触发发送。暂停、无目标、不可发送内容可在提交前结束。手动追加，自动文本可替换同一队列尾部。一次提交可扇出多个目标。取消按 `方向:session:sequence:peer` 定位，关闭某设备的 auto-send 可只取消该设备的自动交付。其他目标还可使用共享内容。[Core 提交](../crates/core/src/features/clipboard/application/send.rs) · [任务键与投影状态](../crates/core/src/features/clipboard/domain/model.rs) · [多目标取消测试](../crates/network/tests/service.rs)
- 文本有每目标排队、发送、等待回执及 Applied/Rejected/Unconfirmed 等结果。文本接收直接进入 ContentReady。图像/文件另有准备、offer、接受、分块、进度和发布。网络连接 generation、接收 epoch、worker 完成及回执决定某条结果能否应用。队列满、离线、取消、源变化/校验失败、回执超时均需保留各自含义。有条件地接受迟到的权威结果，终态且 worker 已释放的行按完成顺序最多保留 64 条。[网络调度](../crates/network/src/transfer/runtime/dispatch.rs) · [超时、回执与行回收](../crates/network/src/transfer/runtime/state.rs) · [文件发布与完整性测试](../crates/network/src/transfer/files/tests.rs)
- 接收方用 IncomingId 答复 offer，按接受策略、可信 peer、接收目录决策。ContentReady 到来时再检查策略，根据真实剪贴板写入结果回报。文件已发布而剪贴板写入失败仍可显示 Saved 和保存路径，用户可稍后 copyReceived。文本历史写入另由 09 处理。应将“字节已传完”“目标已落盘”“应用已成功”“对端已获回执”分别核对。[接收决策与回执](../crates/core/src/features/clipboard/application/receive.rs) · [真实应用失败及已保存文件测试](../crates/core/src/tests/workflows.rs) · [发布后 shutdown 测试](../crates/network/tests/service.rs)

**09　历史行与分页请求。** 外部本地文本和成功应用的远端文本按设置排队记录。队列满或写失败有独立错误路径。存储按条目数/时间保留，记录时应用策略，actor 每 30 秒再 prune，停机排空队列。copyHistory 读行交 07 写回。被删行或已经裁剪的 ID 可返回 NotFound。前端按 session/筛选/来源分页，historyRevision 变化触发失效，切换筛选、会话或取消后迟到结果不能写进当前查询。行的保留期限和查询缓存的寿命应分别审查。[历史 actor](../crates/core/src/features/history/application/runtime.rs) · [存储契约测试](../crates/storage/tests/contract/history.rs) · [分页及取消测试](../apps/desktop/src/features/history/queries/useHistoryQuery.test.ts)

### 10–14　终端工作区与活动呈现

**10　配置记录、运行引用和秘密材料。** SSH 目标、终端、命令、隧道均可创建、修改、复制或删除。复制产生新配置 ID，命令自动输入按顺序保留、替换或删除值。加密材料与目标身份绑定，复制 SSH 配置有独立的凭据和信任处理。校验、保存失败和被引用拒删都有明确返回。启动先冻结计划，References 以 UUID 登记尚未取得 run 的预留，注册成功的 run 改持自身租约。前端对运行中或被引用配置的编辑限制与 Core 删除检查要分别核对。options 先保存再应用引擎，后一步失败可留下已保存值和 service issue。[配置操作](../crates/core/src/features/terminal/application/config.rs) · [预留登记和 Drop](../crates/core/src/features/terminal/application/state.rs) · [启动交接](../crates/core/src/features/terminal/application/start.rs) · [凭据、复制与自动输入集成测试](../crates/core/src/tests/terminal.rs) · [前端可编辑性测试](../apps/desktop/src/features/terminal/configuration.test.ts)

**11　运行所有权、依赖门和 SSH 交互。**

- **根运行。** startLocal 直接分配无配置引用的本机终端。按配置可启动终端、命令、隧道。Manager 登记 Entry 后才启动 PTY、SSH 或转发 worker。前置条件、driver Started、自然退出、显式 stop、父子清理和 shutdown 推进运行。重复 stop 合并等待，宽限期过后可强制停止，仍超时则保留 Stopping(error) 和配置占用。短操作/文件子任务收尾后才能完成父终端。完成时释放租约并通知等待者，结束事件与活动快照分开发布。隧道还持有转发监听和连接，其 local/remote/dynamic 三种方向有真实字节转发测试。[登记及调度](../crates/terminal/src/runtime/schedule.rs) · [完成及释放](../crates/terminal/src/runtime/lifecycle.rs) · [PTY 与停止集成测试](../crates/terminal/tests/lifecycle.rs) · [隧道集成测试](../crates/terminal/tests/ssh.rs) · [超时及迟到完成测试](../crates/terminal/src/runtime/tests.rs)
- **依赖门与共享命令。** 一个 DependencyRunId 连接一个 terminal/tunnel owner 和一个 command run。Shared 选已有合适实例，只有 stopping 实例时可能排队或收到停止错误。AlwaysNew 创建新实例。依赖可因 ready marker、手动 continue 或依赖命令成功退出而放行。已放行的持续命令意外结束可联动停止 owner。Dependent 在最后一个 owner 释放后收尾，Independent 可继续。lifetime 请求能改变策略。自动输入匹配命令输出，错误挂在 command run 上并提示，仍可手工输入。运行、依赖门和共享等待各有独立 ID 或排队顺序，不能共用一个终态。[调度器](../crates/terminal/src/runtime/schedule.rs) · [门和 owner 收尾](../crates/terminal/src/runtime/lifecycle.rs) · [共享释放、自动输入测试](../crates/terminal/tests/lifecycle.rs)
- **SSH 信任与认证。** 每次交互由 PromptId、target config ID、owner run 定位。coordinator 保存 pending reply 和 cancellation token。相同主机密钥可继续，新密钥需确认，变更中止本次启动并登记 issue。replaceHost 核对旧值后，重新启动才生效。密码可由已有加密材料或用户回答提供，remember 延至认证成功，按 auth revision 和取消状态决定能否写回。拒绝、取消、run 停止、服务 closing 会结束相关等待。迟到答复有找不到 prompt、已取消或版本不匹配等分支。[提示和取消](../crates/core/src/features/terminal/application/prompts.rs) · [认证成功回调](../crates/core/src/features/terminal/application/auth.rs) · [真实回环 SSH 的信任顺序和拒绝/取消测试](../crates/core/src/tests/terminal.rs)

**12　打开请求、输出槽、渲染缓冲。** start/startLocal/attach 使用输出 subscription 打开。NativeBackend 把 WebView owner 和独立的 output channel 一起交给宿主。TerminalIo 校验 owner、容量和重复 ID，再分配内部 serial。start 同一次后端调用取得 run 和初始输出。attach 装到已有交互 run。隧道启动也要取得槽，返回时释放，且没有输出流。开始过程中若租约已取消，已返回的终端/隧道会被尝试停止，命令保留给 Manager 管理。Shared 等待可通过 token 取消。已附着后的 detach 只解绑输出。[分发与 start 返回分支](../apps/desktop/src-tauri/src/ipc/terminal_requests.rs) · [宿主槽和身份测试](../apps/desktop/src-tauri/src/ipc/terminal_io.rs) · [Core 丢失启动回复分支](../crates/core/src/features/terminal/application/start.rs)

泵先送回放，再送增量。每个槽最多一帧等待 ACK，有渲染者时等其消费，无渲染者时保留有界缓冲。data/gap 按帧序号确认，gap 给可恢复的字节偏移，closed 表示输出结束。结束、detach、通道发送失败或 owner 更换都能影响泵。等待 ACK 期间没有独立超时。UI 另行处理最小化、重复 attach、切换选中项、结束事件早于打开回复、漏结束事件后按存活快照清理。应分别检查“命令是否启动”“本 WebView 是否拥有输出”“当前是否展示该 run”。[前端流管理](../apps/desktop/src/features/terminal/io/output-stream.ts) · [原生 ACK 适配](../apps/desktop/src/shared/backend.ts) · [回放/EOF 测试](../crates/terminal/src/output.rs) · [迟到回复和背压测试](../apps/desktop/src/features/terminal/io/output-stream.test.ts)

**13　目录短操作、长任务、原生选择器。** 仅运行中的 SSH 终端提供文件连接。browse/mkdir/rename 按父 run 登记短操作和取消 token，完成返回结果并发送 ShortFinished。目录 Query 按 session/run/path 隔离。upload/download/deleteFiles 登记有独立 ID 的长任务，流经 Starting、进度、Stopping 和含 result/cleanup issues 的结束事件。取消、父会话停止、I/O 超时、目标冲突（fail/skip/overwrite）、符号链接和提交回执丢失分别影响结果及清理。stopFiles 超时可返回错误并保留条目等真实完成。UI 以任务 ID 更新同一通知，任务消失后若仍未收到结束事件，等待 1.5 秒提示结果未知。[文件登记及收尾](../crates/terminal/src/runtime/files.rs) · [通知](../apps/desktop/src/features/terminal/TerminalNotices.tsx) · [SFTP 冲突、取消、提交回执及临时路径测试](../crates/terminal/tests/ssh.rs) · [父会话等待迟到完成测试](../crates/terminal/src/runtime/tests.rs)

原生 picker 值得作为横跨 05、08、13 的短流程。一次异步调用持有预先选定的接收者（App，或 workspace + 父 run 和远端路径），协议无独立对话框 ID。取消返回空选择并正常结束。选中才保存目录、提交发送或启动文件任务，后续失败传回调用者。下载目录选择器还记住上次选中的本地目录。SFTP 任务此时可能尚未创建。picker 的 Done 不能用于判定传输完成。[选择器用例和取消测试](../apps/desktop/src-tauri/src/features/file_selection/application.rs) · [原生目录记忆](../apps/desktop/src-tauri/src/features/file_selection/adapters.rs) · [SFTP 目标适配](../apps/desktop/src-tauri/src/app/adapters/terminal_files.rs)

**14　活动记录与展示。** 07/08 生成带序号的 Copied/Sent/Received 记录，文本交付按 MessageId 对应到目标回执，内容活动还按任务和阶段定位。首帧、隐藏恢复和 session 切换推进水位，抑制历史重演。随后才按新序号或已有交付结果的变化生成提示。MailboxProvider 保留分组摘要并按 ID 更新，用户确认清除分组，会话切换重置。动画按活动、播放阶段和动画完成回调推进，页面卸载释放监听及场景资源，隐藏或减少动态效果可改变播放路径。信箱确认和动画完成都不写回网络交付状态。[活动水位](../apps/desktop/src/shared/activity-cues.ts) · [信箱持有者](../apps/desktop/src/features/mailbox/MailboxProvider.tsx) · [动画资源](../apps/desktop/src/features/mascot/Mascot.tsx) · [交付投影测试](../apps/desktop/src/app/snapshot-projection.test.ts) · [信箱测试](../apps/desktop/src/features/mailbox/ActivityInbox.test.ts) · [播放测试](../apps/desktop/src/features/mascot/playback.test.ts)

## 三、公开命令逐项映射

按 schema 的线上拼写列出。实际注册的 Tauri 命令共 3 个。`request` 有 24 个顶层变体，含一个 `terminal` 信封。该信封还含 25 个动作。下表数字对应第一节。一项涉及两条流程时，以箭头表示交接。[注册处](../apps/desktop/src-tauri/src/app/bootstrap.rs) · [三个入口](../apps/desktop/src-tauri/src/ipc/entry.rs) · [普通分发](../apps/desktop/src-tauri/src/ipc/router.rs) · [终端分发](../apps/desktop/src-tauri/src/ipc/terminal_requests.rs)

| Tauri 命令 | 流程 | 请求效果 |
|---|---|---|
| `connect` | 04 → 01、12 | 申请订阅、确保 Core 已启动、安装泵与 owner，返回初始 Connection。 |
| `disconnect` | 04 → 12 | 按订阅 ID 撤销登记及其输出槽。 |
| `request` | 01、04 → 以下各项 | 退出阶段限制命令。终端信封还要验证当前 WebView owner。 |

| Request | 流程 | 作用对象 |
|---|---|---|
| `terminal` | 10–13 | owner + 下表 TerminalAction。 |
| `discover` | 06 | 刷新 nearby 与本机地址。 |
| `beginPairing` | 06 | 按地址和可选预期身份创建一轮配对。 |
| `acceptPairing` | 06 | 同意指定配对请求。 |
| `pairingCode` | 06 | 给指定配对提交验证码。 |
| `dismissPairing` | 06 | 取消未结束会话，或清除其展示。 |
| `updateSyncSettings` | 05 → 06–09 | 提交同步策略补丁。 |
| `updateLocalDevice` | 05 → 06 | 提交本机名称、配对监听端口补丁。 |
| `configurePeer` | 06 → 05、07 | 按 noobId 更新设备设置并协调应用。 |
| `selectTargets` | 05 → 08 | 保存手动发送的目标集合。 |
| `unpair` | 06 → 05 | 移除持久信任、撤销连接。 |
| `sendCurrent` | 07 → 08 | 读当前内容并提交，返回 MessageId。 |
| `selectFiles` | 08 | 原生文件选择后按已选目标发送，返回 Done。 |
| `selectReceiveDirectory` | 05 → 08 | 选择并保存以后接收文件的目录。 |
| `cancelTransfer` | 08 | 按传输键及方向取消一条目标交付。 |
| `copyReceived` | 08 → 07 | 查已保存路径并写入本机剪贴板。 |
| `queryHistory` | 09 | 按筛选和 offset 查询一页。 |
| `copyHistory` | 09 → 07 | 按持久行 ID 取文本并回写。 |
| `deleteHistory` | 09 | 删除单个 ID。 |
| `clearHistory` | 09 | 清空历史。 |
| `installUpdate` | 03 → 01 | 安装当前已验证包并重启。 |
| `hostPreferences` | 02 → 04 | 读取/补丁/一次性迁移，返回 host 快照。 |
| `acknowledgeNavigation` | 02 | 按导航 ID 清除匹配待办。 |
| `probe` | 07、08 | 诊断专用。`copy` 注入本地复制，`receive` 让隔离对端向本机发送。 |

| TerminalAction | 流程 | 作用对象 |
|---|---|---|
| `saveConfig` | 10 | 可选配置 ID 区分新增和更新，类型区分四类配置。 |
| `copyConfig` | 10 | 复制指定类型和 ID，返回新 ID。 |
| `deleteConfig` | 10 | 删除指定类型和 ID，受引用检查约束。 |
| `startLocal` | 11 → 12 | 新本机终端和初始输出。 |
| `start` | 10 → 11、12 | 按配置启动，命令可按策略复用。 |
| `attach` | 12 | 给已有终端或命令附着新输出。 |
| `ack` | 12 | 按 owner、subscription 和预期帧序号放行下一帧。 |
| `detach` | 12 | 按 owner 和 subscription 解绑。 |
| `stop` | 11 → 13 | 按 run 类型和 ID 停会话、命令或隧道。 |
| `input` | 12 → 11 | 给交互 run 写入字节。 |
| `resize` | 12 → 11 | 更新交互 run 的终端行列数。 |
| `continue` | 11 | 按 dependency ID 放行依赖门。 |
| `lifetime` | 11 | 按 command run ID 改变生命周期策略。 |
| `confirmHost` | 11 → 10 | 按 prompt ID 接受或拒绝首次信任。 |
| `password` | 11 → 10 | 按 prompt ID 答复密码和 remember 选择。 |
| `cancelPrompt` | 11 | 取消指定交互等待。 |
| `replaceHost` | 10 → 11 | 对照预期旧值更新指定 SSH target 的信任。 |
| `browse` | 13 | 按父 run 和可选远端路径读取目录。 |
| `mkdir` | 13 | 父 run 下的建目录短操作。 |
| `rename` | 13 | 父 run 下的改名短操作。 |
| `upload` | 13 | 选择本地文件/目录，向指定远端目录提交任务。 |
| `download` | 13 | 选择本地目录，提交远端路径下载任务。 |
| `deleteFiles` | 13 | 按父 run 和远端路径提交删除任务。 |
| `stopFiles` | 13 | 按文件任务 ID 取消。 |
| `options` | 10 → 11–13 | 保存停止、连接、请求、回放等参数并应用引擎。 |

## 四、外部事件与后台触发逐项映射

命令回复回答某次请求，异步回执、快照和结束事件反映资源的后续状态。

| 原生、WebView 或调度入口 | 流程 | 接收方及效果 |
|---|---|---|
| Tauri setup。前端 bootstrap。手动重新连接 | 01、04 | 创建 Runtime 及其任务。创建订阅。重新连接时申请新代次。 |
| single-instance 回调。macOS Reopen。Windows 托盘左键释放。`tray-open` | 02 | 显示主窗口。 |
| `tray-transfers`。`tray-settings` | 02 | 显示主窗口并分别投递 transfers/settings 导航。 |
| 主窗口 CloseRequested。Focused(true) | 02 → 01、04 | 尝试隐藏或放行原生关闭。获得焦点更新 visible。真正退出另经 ExitRequested。 |
| `app-quit`。`tray-quit`。原生确认、取消、清理失败提示 | 01 | 进入用户退出尝试。对话框结果需匹配有效 ticket。 |
| OS ExitRequested。宿主主动 exit/restart | 01、03 | 先阻止未经清理的退出。OS 可抢占确认。完成后允许退出或重启。 |
| 浏览器 pagehide、应用 dispose | 04、12、14 | 卸载界面，取消连接、输出、查询和订阅监听。 |
| 浏览器 languagechange、focus、OS locale 结果、i18n languageChanged | 02 | 重读偏好、解析系统语言、更新菜单文字。异步结果检查代次。 |
| 原生文件/目录选择完成、取消、报错 | 05、08、13 | 按原始调用目标保存或提交，取消分支没有新传输实例。 |
| 原生 drag `enter`、`over`、`drop`、`leave` | 待定 | 适配器将 enter/over 转为 over。本次未找到生产功能注册 onFileDrop 消费者。 |
| 更新检查开始、无更新、下载/校验成功、超时或失败、安装完成/失败 | 03 → 01 | 每轮检查后等待 6 小时。可见状态从已验证包开始，安装失败可恢复。 |
| backend 状态 watch、window/preferences/updater watch | 01、02、03 → 04 | Runtime 更新托盘和带独立 revision 的 host 快照。 |
| Ghostty 输入、ResizeObserver、解析完成、标签最小化、重新选中或视图卸载 | 12 | 写输入、调大小、确认帧。分别处理缓冲区、监听者和显示意图。 |
| visibilitychange、reduced-motion 媒体变化、动画 finished、信箱确认 | 14 | 更新演出、释放渲染资源或清分组。业务结果仍来自快照。 |

原生入口、拖放适配及观察者可在此核对。[原生事件](../apps/desktop/src-tauri/src/app/events.rs) · [托盘事件](../apps/desktop/src-tauri/src/features/tray/adapters.rs) · [前端启动与卸载](../apps/desktop/src/app/bootstrap.tsx) · [WebView 适配器](../apps/desktop/src/shared/backend.ts) · [终端渲染者](../apps/desktop/src/features/terminal/TerminalView.tsx)

| 原生 IPC 返回或推送 | 流程 | 谁消费，推进什么 |
|---|---|---|
| connect 的 Connection | 04 | 初始 backend、host、diagnostic。合并连接尚未返回时到达的帧。 |
| Frame.`snapshot` | 04 → 05–14 中对应业务 | 更新 Core session/revision 的快照，驱动查询失效和存活资源核对。 |
| Frame.`recovered` | 04、12、14 | 重新可见时补齐现状，协调活动 run 和活动水位。 |
| Frame.`host` | 02、03 → 04 | 按 host revision 接受窗口、导航、偏好、托盘和更新状态。 |
| Frame.`stopped` | 01 → 04 | 前端标记离线并保留最后快照，重连建立新订阅。 |
| Frame.`terminalEnded` | 11–13 | 保留 kind/id、结果、错误和清理问题。结束 run 或文件通知。 |
| Frame.`terminalLagged` | 04、12、13 | 结束事件流落后，宿主重新订阅、前端提示。文件结果可能未知。 |
| TerminalOutputFrame.`data` | 12 | 交付 sequence、offset 和 bytes，消费完成后 ACK。 |
| TerminalOutputFrame.`gap` | 12 | 用可用 offset 重置回放窗口，处理后 ACK。 |
| TerminalOutputFrame.`closed` | 12 | 输出 EOF，将本地缓冲标为 closed。运行结果另等结束事件。 |
| Reply.`terminalSaved`、`terminalOpened`、`terminalDirectory` | 分别 10、11/12、13 | 返回配置 ID、run target、目录列表。 |
| Reply.`sent`、`saved`、`history`、`host` | 分别 08、05、09、02/04 | 返回消息 ID、配置版本、历史页、host 投影。 |
| Reply.`done`、命令错误 | 相应命令所属流程 | Done 随命令语义而定，可仅表示 picker 已返回或文件任务已登记。迟到业务回复按前端连接代次处理。 |

枚举和接收点可逐项对照。[Frame、Reply、Connection](../apps/desktop/src-tauri/src/ipc/contracts/connection.rs) · [输出帧](../apps/desktop/src-tauri/src/ipc/contracts/terminal.rs) · [发送泵](../apps/desktop/src-tauri/src/ipc/subscription.rs) · [前端分发](../apps/desktop/src/app/backend-subscription.ts)

| Core 及依赖服务的输入、回调或时钟 | 流程 | 引起的推进 |
|---|---|---|
| 原生 clipboard 快照、health 的 Starting、Ready、Unavailable、Stopped、preview worker 返回 | 07 → 08、09 | 更新观察值、路由和历史，报告健康状态，按 revision 接受预览。 |
| 配置保存结果、config/devices/sync/history/network/terminal watch 变化 | 05–13 → 04 | 对应 actor 应用配置，supervisor 合成新版本。异常关闭也可触发 01。 |
| 设备 5 秒 tick、ServiceResolved、ServiceRemoved、手动刷新结果 | 06 → 07 | 重查接口、更新发现地址、协调可信配置，改变可连接设备。 |
| 入站 accept、握手完成/失败、拨号重试 tick、Connected、Offline、会话代次结束 | 06 → 07、08 | 采用或丢弃候选连接，按代次改变路由，断开时处理在途交付。 |
| 配对内部 Offered、Progress、Verified、Completed、Failed、码重试、会话超时 | 06 | 更新同一 PairingId 的协议阶段并回收工作。 |
| NetworkEvent.`PairingOffered` | 06 | 占用当前配对交互或在已有交互时取消新请求。 |
| NetworkEvent.`PairingVerified` | 06 → 05 | 检查预期身份、保存信任、答复是否成功。 |
| NetworkEvent.`IncomingOffer` | 08 | 针对 IncomingId 答复接收或拒绝。 |
| NetworkEvent.`ContentReady` | 08 → 07、09 | 应用到本机剪贴板，报告实际 outcome，必要时记录文本历史。 |
| 网络会话 Hello、Device、Paused、State、Unpaired、Ping、Pong | 06 → 07、08 | 协议握手、认证后名称、暂停/接收 epoch、解除配对和连接保活。 |
| Text、Applied、Rejected、Offer、Accept、Chunk、ChunkAck、Finish、Cancel、Outcome | 08 | 文本应用/回执。图像和文件的接收协商、分块、取消和最终结果。 |
| 会话 Started/Written、传输 worker Progress、Ready、Finished、交付 deadline | 08 | 更新目标行和应用等待，处理超时与迟到回执，回收共享资源。 |
| 历史记录/查询等存储回复、30 秒 prune tick、停机排空 | 09 → 04 | 修改、裁剪及发布 historyRevision，通知 Query 失效。 |
| Core advisory Event.Transfer、Event.HistoryChanged | 08、09 | supervisor 发布给可选观察者。桌面订阅读取快照获得可恢复业务状态。 |
| SSH 地址解析、主机校验、请求凭据、认证成功/拒绝、交互取消 | 10、11 | 关联 owner/target/prompt，核对主机密钥、决定是否保存密码及是否继续启动。 |
| DriverEvent.Resolved、Started、Ready、AutoInputFailed、Cleaning、Forced、StopFailed、Finished | 11 | 地址、已启动、依赖放行、输入提示失败、清理及真实结束。 |
| DriverEvent.FileStarted、FileProgress、FileFinished、ShortFinished | 13 → 11 | 更新短/长操作及进度，完成后唤醒等待收尾的父会话。 |
| Force、StopExpired、FileStopExpired、PendingChanged、ForceAll | 11、13、01 | 宽限期、未确认停止、等待共享实例的变化、服务停机时强制收尾。 |
| TerminalEvent.TerminalEnded、CommandEnded、TunnelEnded、FileOperationEnded、流 lag/关闭 | 11–13 → 04 | 宿主统一映射成带 kind 的结束帧。lag 会重订阅，终端事件流关闭仅停止该分支。 |
| 输出初始回放、增量、Lagged、EOF、output channel 发送失败、ACK/取消唤醒 | 12 | 返回 data/gap/closed 或退出泵。最终按 owner、subscription、serial 尝试清槽。 |
| 前端派生 copied、sent、received、applied、rejected、reset | 14 | 驱动活动、信箱和动画，reset 对应切换 Core session。 |

Core 的 network inbox 只有四种工作事件。路由队列满时还会分别取消配对、回报未保存、拒绝 offer 或回报内容拒绝。进度、领域结束事件和快照各有单独载体。[网络事件](../crates/network/src/event.rs) · [Core 路由与拒绝分支](../crates/core/src/app/routing.rs) · [网络消息](../crates/network/src/transfer/protocol.rs) · [终端 driver 事件](../crates/terminal/src/backend/mod.rs) · [终端领域结束事件](../crates/terminal/src/model/data.rs) · [活动事件](../apps/desktop/src/shared/activity-cues.ts)

## 五、未归类项、共享边界和测试证据的限度

- **公开命令均已归类。** 按真实宿主注册表及 schema 核对。preview 的同名实现是 UI 替身，probe 的两个动作是诊断入口。Core 还提供独立调用者使用的 API，例如 send_to、subscribe_events。生产 WebView 没有与它们一一对应的命令。[宿主注册](../apps/desktop/src-tauri/src/app/bootstrap.rs) · [诊断入口](../apps/desktop/src-tauri/src/diagnostics.rs) · [Core 公开面](../crates/core/src/api.rs)
- **拖放是已声明、业务归属待定的入口。** BackendTransport 和 NativeBackend 提供 onFileDrop，当前生产 feature 未找到调用点，无法据此归给设备发送或 SFTP 上传。两条已接通的文件选择路径都经过 FileSelection。[前端端口](../apps/desktop/src/shared/backend-contract.ts) · [原生适配器](../apps/desktop/src/shared/backend.ts) · [宿主选择用例](../apps/desktop/src-tauri/src/features/file_selection/application.rs)
- **同名概念有不同的实例边界。** 设备配对信任按 noobId 保存，SSH 主机信任按 SSH target config ID 保存。08 的 cancelTransfer 和 13 的 stopFiles 接受不同的键，退出确认计数只读取 08 的快照。前端 Query abort 可抑制迟到目录或历史结果。browse IPC 自建 token，UI 放弃查询不能证明后端短操作已取消。[配对](../crates/core/src/features/devices/application/pairing.rs) · [SSH 提示](../crates/core/src/features/terminal/application/prompts.rs) · [退出计数](../apps/desktop/src-tauri/src/app/adapters/core.rs) · [browse 适配](../apps/desktop/src-tauri/src/ipc/terminal_requests.rs) · [目录查询](../apps/desktop/src/features/terminal/queries/useRemoteDirectoryQuery.ts)
- **系统托管动作和纯展示资源。** 原生预定义编辑菜单等交给系统。Ghostty 视图、Query 缓存、信箱和动画各自有释放点，已归给 04、09、12–14。原生菜单 quit 则显式进入 01。仓库中的宿主端口测试、前端 transport 替身测试、本机 PTY 与回环 SSH/SFTP 集成测试提供不同粒度的证据。跨系统窗口/托盘、真实更新安装器和完整 WebView 时序仍需分别验证。[原生菜单](../apps/desktop/src/shared/native-menu.ts) · [测试与实机验收说明](testing.md)

## 六、下一轮建议只审查 12：一次终端打开请求如何交接并释放输出租约

优先选这条，是因为同一次操作跨过三个独立决定。它们分别是 Manager 是否已创建或复用 run，宿主是否仍持有该输出槽，WebView 是否仍要展示它。现有测试分别捕捉了“结束早于 start 回复”“旧槽 finish 晚于槽位复用”“渲染消费慢于生产”。代码还明确区分取消时新终端/隧道与命令的清理方式。这个范围足以验证业务可见的错误，同时只需追到 Manager 对运行的登记、复用和清理交接。[宿主打开与清理分支](../apps/desktop/src-tauri/src/ipc/terminal_requests.rs) · [宿主槽测试](../apps/desktop/src-tauri/src/ipc/terminal_io.rs) · [前端乱序测试](../apps/desktop/src/features/terminal/io/output-stream.test.ts)

| 下一轮的审查约定 | 范围 |
|---|---|
| 起点 | 已连接 WebView 在 TerminalStreams.open 为 startLocal/start/attach 创建 subscription、pending buffer 和 AbortController。另取 owner 正在被 connect/disconnect 替换的边界输入。 |
| 追踪对象 | 同时记录 WebView generation/owner、输出 subscription/serial、打开意图、返回的 run kind/id、帧 sequence/offset。分别标记谁能释放 slot、buffer、renderer listener、run 和配置预留。 |
| 终点 | 开启失败/取消且待办和租约收尾。或已附着，随后因 detach、EOF、run 结束、owner 更换、channel 失败而释放。逐项记录真实 run 最后由谁管理，并区分 EOF 后 UI 缓冲可继续存在的情形。 |
| 纳入代码 | [前端流](../apps/desktop/src/features/terminal/io/output-stream.ts)、[回放缓冲](../apps/desktop/src/features/terminal/io/replay-buffer.ts)、[原生 transport](../apps/desktop/src/shared/backend.ts)、[渲染者](../apps/desktop/src/features/terminal/TerminalView.tsx)、[订阅登记](../apps/desktop/src-tauri/src/ipc/subscription.rs)、[终端 IPC](../apps/desktop/src-tauri/src/ipc/terminal_requests.rs)、[TerminalIo](../apps/desktop/src-tauri/src/ipc/terminal_io.rs)。Core 追到[启动回复交接](../crates/core/src/features/terminal/application/start.rs)、[Shared 等待与输出注册](../crates/terminal/src/runtime/schedule.rs)、[回放游标与 EOF](../crates/terminal/src/output.rs)。 |
| 需要枚举的交错 | 首帧/快照/terminalEnded 早于打开回复。Shared 等待时取消或换 owner。新 run 已登记但回复丢失。同 run 并发 start/attach。最小化后迟到回复。旧 owner 的 detach、旧 serial 的 finish、错误或重复 ACK。消费变慢后 gap。正在等 ACK 时 EOF、断线或 dispose。lag 后只收到存活快照。 |
| 核对的可观察结果 | 至多一帧等待确认。旧请求是否能夺焦、复活 buffer 或删除新槽。每种取消是否会孤立新 run 或误停共享 run。无 ACK 时由哪个事件实际唤醒并释放。丢失结束事件时 UI 依据什么回收。请求成功与实际接管之间还存在哪些窗口。尤其要核对同一 owner 内复用 subscription 时的迟到 ACK/detach。serial 只参与内部 finish 检查，未随这两条命令传输。 |
| 证据与交付 | 对每一对“当前状态 × 到达事件”列出条件、状态写入者、副作用、保留/释放的资源及测试名。优先核对 [TerminalIo 两个竞态用例](../apps/desktop/src-tauri/src/ipc/terminal_io.rs)、[前端四个流用例](../apps/desktop/src/features/terminal/io/output-stream.test.ts)、[跨代连接用例](../apps/desktop/src/app/backend-subscription.test.ts)、[回放测试](../crates/terminal/src/output.rs)、[共享依赖集成测试](../crates/terminal/tests/lifecycle.rs)。跨真实 Tauri Channel 组合后尚无直接断言的时序，单列为待验证。 |
