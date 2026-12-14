# nooboard-network

库接口参考，面向调用者与维护者。[应用使用](../../README.md) · [开发指南](../../docs/development.md) · [测试与实机验收](../../docs/testing.md)

通过消息通信提供设备发现、身份配对、可信连接和内容传输。`Network` 是统一业务请求句柄，`NetworkService` 管理生命周期，`NetworkEvents` 独占事件接收；三者都由 `api` 提供，内部功能模块不对调用者开放。network 不依赖 clipboard、storage、identity 或 core。

## 职责边界

| 层                    | 职责                                                                   |
| --------------------- | ---------------------------------------------------------------------- |
| `api.rs`              | 定义生命周期所有者、请求句柄、单消费者事件接收端；统一导出公开数据类型 |
| 顶层 `runtime/`       | 装配子 runtime，连接内部通道，聚合状态，监督退出并等待清理             |
| 功能模块的 `runtime`  | 拥有该功能的实例、状态和任务，处理请求及内部事件                       |
| 功能模块的 `model.rs` | 请求、结果、标识符和状态等数据定义；不创建后台任务                     |
| 功能内部实现          | TLS、配对协议、mDNS、文件暂存等具体机制                          |

`NetworkService::start(options, dependencies)` 接收调用方注入的公开证书与签名能力，再创建监听器和四个子 runtime。APP 身份私钥由独立的 [Identity Service](../identity/README.md) 持有，Core 在两个服务之间适配；Network 不加载、生成或保存 APP 身份私钥。

core 决定发送目标、自动/手动策略、是否接受内容、接收目录，以及如何应用到剪贴板。core 也负责持久化公开的可信设备记录。network 负责执行传输、验证身份和内容、维护连接，以及报告实际结果。文件暂存属于 network；身份凭据属于独立 Identity Service，storage 继续只处理文本历史和文本配置。

## 文件结构

```text
src/
├── lib.rs                  # 私有模块声明；只执行 pub use api::*
├── api.rs                  # NetworkService / Network / NetworkEvents 与公开类型
├── options.rs              # 启动配置及约束
├── error.rs                # 公开错误类别与内部诊断
├── event.rs                # 需要上游处理的业务事件
├── runtime/
│   ├── mod.rs              # 装配、监督、关闭
│   └── model.rs            # NetworkStatus、ServiceState
├── local.rs                # 公开证书与调用方签名能力端口
├── random.rs               # 协议会话的随机命名空间
├── peers/
│   ├── model.rs            # 公开身份、可信设备记录
│   └── certificate.rs      # 公共证书解析、设备 ID 和指纹
├── discovery/
│   ├── runtime.rs          # 发现的启停、刷新和地址查询
│   ├── model.rs            # 附近设备、本机地址
│   ├── mdns.rs             # 未认证的 mDNS 地址提示
│   └── interfaces.rs       # 网卡枚举与监听地址筛选
├── pairing/
│   ├── runtime.rs          # 配对操作、状态和保存确认
│   ├── model.rs            # 配对 ID、阶段和快照
│   ├── endpoint.rs         # 配对监听与会话任务
│   ├── session.rs          # 一次性配对码流程
│   ├── crypto.rs           # PAKE 与加密信道
│   └── wire.rs             # 私有配对报文
├── connections/
│   ├── runtime.rs          # 信任、连接仲裁、独立重连
│   ├── dial.rs             # 有界连接尝试与跨轮地址轮换
│   ├── model.rs            # 连接快照
│   ├── session.rs          # 会话读写和心跳
│   ├── queue.rs            # 每个设备的有界发送队列
│   └── transport/          # 私有 TLS 1.3 传输及认证测试
└── transfer/
    ├── model.rs            # 发送请求、内容、操作 ID、结果
    ├── protocol.rs         # 私有 v4 报文、帧边界和校验
    ├── runtime/
    │   ├── mod.rs          # 状态所有者与任务生命周期
    │   ├── dispatch.rs     # API 请求和连接事件入口
    │   ├── sending.rs      # 提交、准备和取消发送
    │   ├── receiving.rs    # 接收决策、应用确认、报文路由
    │   └── state.rs        # 状态归并、期限和保留策略
    ├── outgoing.rs         # 单目标文件/图片发送流程
    ├── incoming.rs         # 接收、校验、落盘和应用确认
    └── files/
        ├── prepare.rs     # 固定发送源，所有目标共享相同字节
        ├── archive.rs     # 逐个打包显式选择的文件夹，保留根目录和空目录
        ├── receive.rs     # 顺序写入、哈希校验及批次发布
        ├── filesystem.rs  # 安全文件名、租约、平台独占重命名
        └── tests.rs        # 真实临时目录测试
```

各功能目录的 `mod.rs` 只在 crate 内组织实现。调用者不需要导入 `pairing`、`connections` 或 `transfer`；需要显式标注类型时，从 crate 根导入相应公开类型。

## 工作流程

### 启动与关闭

`Options + NetworkDependencies` → `NetworkService::start` → 使用调用方身份能力 → 绑定监听器 → 启动各子 runtime → 返回 `(NetworkService, Network, NetworkEvents)`。

服务需要在 Tokio runtime 内运行。默认使用固定监听端口。发现驱动异步启动，初始化失败仍可按地址连接，调用 `enable_discovery(true)` 可重试并检查结果。身份必须通过 `NetworkDependencies { identity: LocalIdentity }` 显式提供。`LocalIdentity::new(certificate, signer)` 接收公开证书和 `Arc<dyn IdentitySigner>`；签名接口是同步、有界的能力，不能依赖当前 TLS 任务所在的执行器继续调度。Core 使用 Identity Service 的独立 worker 实现该接口。测试自行生成临时签名器，关闭发现并使用回环临时端口。

Network 不再拥有 `IdentityOptions` 或 `native-credentials` feature。配置中的展示名称及监听地址在启动时确定；更改这些选项需要关闭后重启。关闭顺序为先 Network，后调用方的 Identity Service。

| 对象             | 持有的能力                                      | 共享方式                           |
| ---------------- | ----------------------------------------------- | ---------------------------------- |
| `NetworkService` | 停止信号和监督任务；`shutdown(self)` 等待清理   | 由 core 持有，不可克隆             |
| `Network`        | 请求通道、状态快照与订阅；业务方法都在这里      | 可克隆给多个任务，共享同一运行实例 |
| `NetworkEvents`  | 需要上游处理的事件队列；`next_event(&mut self)` | 移交给一个事件处理任务，不可克隆   |

`NetworkService::shutdown(self).await` 通知子 runtime 停止并等待监听、会话、配对、发现和文件任务清理。它不依赖请求句柄或事件接收端被释放。文件提交一旦开始会等待其实际结果，已开始的请求仍可能返回成功；新的请求和仍在等待队列容量的请求返回 `Stopped`。事件接收等待被唤醒并返回 `None`，不再交付尚未处理的队列内容。请求句柄仍可读取最终状态。

`NetworkService` 的 `Drop` 发出停止信号；需要确认资源已释放时必须等待 `shutdown`。释放部分或全部 `Network` 句柄不会关闭服务。释放 `NetworkEvents` 也不关闭服务，此后需要上游处理的新入站工作会被拒绝；已交付或排队的工作继续遵守原来的超时、取消和落盘结果语义。

### 配对与信任

1. `start_pairing(addresses)` 返回配对 ID；接收端得到 `PairingOffered`，决定是否 `accept_pairing`。
2. 接收端从状态获取一次性代码，发起端调用 `submit_pairing_code`。发现信息本身不构成信任。
3. 验证成功后收到 `PairingVerified { peer, .. }`。这是公开证书、设备 ID 和地址组成的记录，可以序列化为文本。
4. 调用者保存该记录，再调用 `complete_pairing(id, true)`；保存失败则传 `false`。只有确认保存后，network 才激活本端信任。
5. 重启时通过 `Options.trusted_peers` 恢复记录。`trust_peer` 也可安装调用者已保存并授权的记录。`revoke_peer` 立即撤销运行时信任；调用者同时负责删除持久化记录。

配对保存后会暂缓建立业务连接，直到本次配对流程结束，避免另一端尚在保存时被误判为解除配对。在线撤销会丢弃排队内容，并尽力在当前认证连接上发送 `Unpaired`；断线或离线撤销后，对方再次连接时也能得到回执。即使最后一个可信设备已删除，监听器仍保留此状态回复能力。

TLS 先验证客户端持有其证书对应的私钥，业务连接再检查已保存的完整证书。未授权客户端只能得到未配对回复，无法传输内容；客户端只接受预期设备的已固定证书所签署的 TLS 会话中的回复。收到回执后，`ConnectionStatus.unpaired_notice` 携带当前运行期的通知编号并停止重试，记录本身由调用者决定保留或删除。重复发现广播不会清除回执；设备消失后再次出现、重新配对或服务重启会允许重新核对。

`set_paused` 单独传递本机的同步暂停标记，`ConnectionStatus.paused` 表示对方的暂停标记，与 `accepting` 分开。调用者仍负责发送策略和接收开关。协议已升级到 v4（ALPN `nooboard/4`），两端必须使用支持该版本的应用。

已结束的配对无法取消，接口返回 `NotFound` 并保持原来的完成状态或失败原因。

两端保存不是跨设备数据库事务；一端在另一端失败前已经保存时，其公开记录可能仍存在，后续可重新配对或撤销。APP 私钥由独立 Identity Service 管理；TLS 通过注入的签名能力使用它，不通过 Network API 传递。

### 发送与接收

```text
core ── SendRequest ──> api ── 请求通道 ──> transfer runtime
                                              │
                         固定内容 → 每目标队列 → 已认证连接
                                              │
core <── 状态快照 <─────────────────────────────┘

已认证连接 → 接收文字 ───────────────────> ContentReady
           → 图片/文件 Offer → IncomingOffer → core 接受/拒绝
                                      接受 → 接收与校验 → ContentReady
core 应用内容 → complete_incoming → network 回执 → 发送端更新结果
```

`IncomingOffer` 和 `ContentReady` 同时携带本端决策 ID 与传输 ID，供上游可靠关联状态。接收方可以用 `cancel_incoming(peer, transfer_id)` 请求取消尚未交付应用的接收工作，已经应用或发布的结果不会回滚。

文字直接交付 `ContentReady`；图片和文件先通过 `IncomingOffer` 请求决策。接受文件必须提供目录，接受图片使用 `directory: None`。network 检查 PNG 签名和大小，不负责图像解码或剪贴板格式转换。

文件发送前暂存一份固定内容，再分发给各目标。源文件变化会使准备失败。接收端使用临时目录、顺序偏移及 SHA-256 校验；单文件独占重命名，多文件发布为一个完整子目录，已有文件不会被覆盖。图片只在临时目录中校验，最终作为 PNG 字节交给上游。当前限制为文字 1 MiB、图片 64 MiB、最多 256 个普通文件、单文件 2 GiB、批次 8 GiB。

`OutgoingContent::Files` 只接受普通文件。`OutgoingContent::Selection` 按顺序接受 `FileSource::File` 和 `FileSource::ZipFolder`。准备阶段把每个文件夹分别压缩为 `文件夹名.zip`，保留根目录和空目录。每个 ZIP 按一个文件计数，体积按压缩后的实际字节数计算。各目标共享一次准备结果，接收端按普通文件保存。

含文件夹的批次在 `Preparing` 阶段通过 `TransferStatus.packing` 报告已处理的文件数和已读取的原始字节数。计数包含混选的普通文件，不计目录和 ZIP 校验时的二次读取。各目标共享进度，界面只取一份。发送阶段的字节数则按线上实际传输的文件计算。

单个 ZIP 最多容纳 100,000 个条目，条目路径合计最多 16 MiB，以限制中央目录的内存占用。遇到符号链接、特殊文件、包含暂存根目录的文件夹或无法安全表示的路径时，整批准备失败。条目名须为 UTF-8，路径分量不能包含反斜线或冒号。

`send` 返回 ID 只表示接受操作。发送到离线或未就绪的目标会得到该目标的失败状态；其他目标继续执行。`Applied` 只来自接收方应用成功的明确确认；`Saved` 表示文件已发布，不能据此推断已写入剪贴板。超时或失联可能得到 `Unconfirmed`，network 不自动重发。尚保留的操作可以用迟到的真实结果消除不确定性。`cancel_transfer` 取消整个发送操作，`cancel_delivery(peer, id)` 只取消一个发送目标。取消不能撤销已发生的应用或落盘。

`QueuePolicy::ReplaceTail(key)` 只合并相邻、同 key、尚未开始发送的文字；`Append` 形成不可跨越的队列边界。是否合并由调用者决定。连接重新建立后不会重放旧内容。每轮连接尝试最多 10 秒，并为每个设备轮换下一轮的起始地址，避免前面的失效地址长期阻塞后面的可用地址。

### 事件与状态

`NetworkEvents::next_event(&mut self)` 使用有界、单消费者工作队列，承载配对确认、接收决策和内容应用任务。队列满时拒绝新工作；已发布的文件仍保留真实的 `Saved` 结果。正文不进入状态广播，也不出现在默认 Debug 输出中。

`Network::subscribe` 返回最新状态的 watch 订阅，多个观察者可以独立订阅，中间进度可能合并。只有对外可见的状态发生变化时才会通知：内部的期限检查和确认不会唤醒订阅者。传输阶段变化和最后一个字节立即通知，其余字节进度按传输采样，每个传输最多每 100 ms 一次。它不是审计日志；传输按结果产生顺序保留最多 64 条已结束记录，迟到确认会刷新保留顺序；配对保留有限的结束记录。需要长期历史的调用者应自行保存。队列容量、并发操作和对端数量均有限制。

## 调用示例

下面展示公开入口和文字应用回执。示例中的“应用函数”由 core 提供；生产环境应持续消费事件，并为配对、图片及文件提供对应处理。

```rust,no_run
use nooboard_network::{
    ApplicationOutcome, NetworkDependencies, NetworkEvent, NetworkService,
    Options, ReceivedContent, SendRequest,
};

# async fn example(dependencies: NetworkDependencies) -> nooboard_network::Result<()> {
let (service, network, mut events) = NetworkService::start(Options {
    listen: "127.0.0.1:0".parse().unwrap(),
    pairing_listen: "127.0.0.1:0".parse().unwrap(),
    discovery: false,
    ..Options::default()
}, dependencies).await?;

// 请求句柄可克隆；事件接收端整体移动到一个处理任务。
let requests = network.clone();
let consumer = tokio::spawn(async move {
    while let Some(event) = events.next_event().await {
        if let NetworkEvent::ContentReady { id, content: ReceivedContent::Text(text), .. } = event {
            // core 根据 clipboard 的真实应用结果回复。
            let applied = apply_text_in_core(text).await;
            let outcome = if applied { ApplicationOutcome::Applied } else { ApplicationOutcome::Failed };
            if requests.complete_incoming(id, outcome).await.is_err() {
                break;
            }
        }
    }
});

if let Some(peer) = network.status().connections.iter().find(|p| p.accepting) {
    let _operation = network.send(SendRequest::text(vec![peer.peer.clone()], "hello")).await?;
}

// 用户退出时直接关闭；consumer 仍持有请求句柄并等待事件也不会阻碍关闭。
service.shutdown().await?;
consumer.await.expect("event consumer panicked");
assert_eq!(network.status().state, nooboard_network::ServiceState::Stopped);
# Ok(())
# }
# async fn apply_text_in_core(_text: String) -> bool { false }
```

## 验证

```sh
cargo test -p nooboard-network --all-features --locked
cargo clippy -p nooboard-network --all-targets --all-features --locked -- -D warnings
python3 scripts/check_architecture.py
```

普通测试通过公共 API 使用临时身份、临时文件和回环 TCP，覆盖 TLS 信任、配对重试和保存确认、多目标隔离、文本送达与应用回执、文件发布后的关闭，以及在线撤销信任。本 crate 已无系统凭据访问代码，身份持久化测试位于独立 identity crate。

mDNS 需要支持组播回环的环境，单独执行：

```sh
cargo test -p nooboard-network --locked mdns_discovers_updates_and_withdraws_a_peer_without_trusting_it -- --ignored
```

跨机 LAN/VPN 需在对应环境验收；系统身份凭据的原生验收见 identity crate。连接使用 TLS/PAKE 和 v4 内容传输协议；core 持有服务所有者、请求句柄和独占事件接收端。全工作区检查与隔离测试入口见 [测试与实机验收](../../docs/testing.md)。
