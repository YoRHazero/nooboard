# 终端打开请求与输出租约：三份独立审查汇总

基线 `600a3a5`。三位审查者使用独立上下文，各自只收到同一份任务说明。以下比较基于他们分别提交的原报告和对源码的复核。[报告 A](review_a.md) · [报告 B](review_b.md) · [报告 C](review_c.md)

## 一、对当前行为的比较

三人对打开、确认、清理的主路径判断一致。**一次操作有三个可以分别观察的结果**：WebView 的 open 返回什么、宿主是否还持有输出槽、Core 的 run 是否仍然存活。最能区分三者的例子是用户取消后得到 `null`、输出槽已释放，而本机 shell 仍可在下一次快照中出现。

| 当前状态与触发事件 | 发送方的条件与转移 | 接收方的条件、新状态与对外效果 |
|---|---|---|
| 尚未打开，WebView 发 startLocal/start/attach | 新建输出 UUID、AbortController 和 pending buffer，先发布 pending 再 invoke。已有 buffer 的 attach 直接返回目标，并发 attach 可合并。 | 宿主检查连接 owner 和退出状态，再登记带 serial 的槽。start/attach 把槽登记失败统一映射为 `stopped`，内部的容量和重复 ID 错误没有原样对外发布。[前端入口](../../../apps/desktop/src/features/terminal/io/output-stream.ts#L88) · [宿主入口](../../../apps/desktop/src-tauri/src/ipc/entry.rs#L65) · [槽登记](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L61) · [错误映射调用点](../../../apps/desktop/src-tauri/src/ipc/terminal_requests.rs#L465) |
| 已持槽，Core 接受启动或附着 | 启动冻结计划、预占配置，注册或复用 run，再释放启动预占、回复。Shared 可复用合适实例，也可等待旧实例停止。attach 只取已有 run 的流。 | 交互 run 在同一次订阅中取得回放窗口及其末端游标。宿主先把租约移给泵，再回复 `terminalOpened`。隧道也短暂占槽，成功时先释放再返回。打开成功时，底层进程仍可能在启动。[Core 交接](../../../crates/core/src/features/terminal/application/start.rs#L21) · [Shared 选择](../../../crates/terminal/src/runtime/schedule.rs#L141) · [游标](../../../crates/terminal/src/output.rs#L73) · [宿主回复](../../../apps/desktop/src-tauri/src/ipc/terminal_requests.rs#L511) |
| 泵持槽，发送首帧或后续帧 | 首帧是 sequence 1 的 data，可为空。发送 data/gap 前先写入 expected，收到匹配 ACK 才读取下一段。游标落后会报 gap，读尽并关闭后才发无须 ACK 的 closed。 | WebView 可在 open 回复前写入 pending buffer。它追加或按 offset 重置字节，等待监听者消费后确认。视图卸载可保留缓冲，重新挂载时再回放。closed 保留现有字节。即使 Core 已产生 EOF，缺少上一帧 ACK 的泵也可能一直持槽。[泵循环](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L136) · [原生 ACK 适配](../../../apps/desktop/src/shared/backend.ts#L23) · [回放缓冲](../../../apps/desktop/src/features/terminal/io/replay-buffer.ts#L33) |
| 打开尚未结算，用户取消 | JS 立即 abort 并尽力 detach，打开 invoke 仍在等待。若 detach 先于 begin，宿主查无槽，未登记预取消。若取消信号传到已登记的 Shared 等待者，可以唤醒等待。 | 宿主在取得成功的 start 结果后复检 token。此时已取消就尝试 stop 新终端/隧道，等待该次 stop，保留所有 command（含 AlwaysNew）。取消晚于该检查只会解绑输出。attach 没有补偿 stop。JS 收到迟到成功可再 detach，已 abort 的 open 最终返回 `null`，finally 才清 pending。[JS 补发](../../../apps/desktop/src/shared/backend.ts#L37) · [启动复检](../../../apps/desktop/src-tauri/src/ipc/terminal_requests.rs#L511) · [前端结算](../../../apps/desktop/src/features/terminal/io/output-stream.ts#L158) |
| 等待打开回复时先来 Ended、折叠或新的选择 | 结束帧、快照及输出使用独立路径。接收端记录在途期间已结束或已见后消失的 run，继续等原调用回复。 | 回复仍可返回 run，前端依结束记录、折叠和当前选择意图决定保留哪个 buffer 和焦点。收到 Ended 会发布结果通知，快照移除只清理已知 run。若短 run 从未出现在已接收快照里且漏了 Ended，后续空快照不能单独识别这次结束。[接管和结束处理](../../../apps/desktop/src/features/terminal/io/output-stream.ts#L134) · [快照核对](../../../apps/desktop/src/features/terminal/io/output-stream.ts#L187) · [三个乱序用例](../../../apps/desktop/src/features/terminal/io/output-stream.test.ts#L33) |
| stop 超时、断线、换 owner 或泵结束 | stop 超时可让当次及等待共享实例的调用收到错误。单收控制帧 stopped 时前端进入 offline。显式 disconnect、成功安装新 owner 或 Runtime 销毁才有对应的宿主清槽动作。 | 超时回复已经结算，迟到的 Finished 或子任务完成仍能改变 run 的快照、释放配置并产生最终通知。offline 保留最后快照，同代次在途 open 仍可能结算。重连、dispose 或接纳新 Core session 才 reset 终端。旧泵 finish 校验 serial；线上 ACK/detach 没有 serial，正常调用靠新 UUID 区分实例。[停止超时](../../../crates/terminal/src/runtime/lifecycle.rs#L166) · [迟到完成测试](../../../crates/terminal/src/runtime/tests.rs#L157) · [断线处理](../../../apps/desktop/src/app/backend-subscription.ts#L121) · [槽清理](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L96) |

**三份描述的侧重点不同，未发现相互冲突的状态转移。** A 把 run 所有者追到最后一条依赖边的释放，解释了为什么面板数量无法决定 command 的寿命。B 追到通知与回复的发布顺序，说明 host 已安排泵时 UI 仍可能先接到 Ended。C 区分了普通 WebView abort 与 Rust future 被销毁，指出前者发送 detach，后者在当前实现里没有租约析构清槽。这些补充在不同层回答同一问题，没有为已完成的 Promise 增加第二个结果。[A 的 Shared 分析](review_a.md#L21) · [B 的事件顺序](review_b.md#L34) · [C 的乱序与超时分析](review_c.md#L33)

## 二、对重构建议的比较

### 三人提出了相同的三项等价精简

| 删除对象 | 等价写法和必须保留的条件 | 证据边界 |
|---|---|---|
| JS 回放缓冲的私有 `end` 字段及其赋值 | 用 `offset !== this.offset + BigInt(this.length)` 判断是否连续。gap 设起点并清长度，裁剪把相同数量从 length 移到 offset。dispose 后 abort 阻止继续接收。公开 bytes/offset/closed、listener 调用位置和 ACK 顺序均保持。 | 现有测试断言裁剪后的 offset、字节和等待消费。gap、不连续帧及 dispose 后的等价性来自不变量。[实现](../../../apps/desktop/src/features/terminal/io/replay-buffer.ts#L33) · [测试](../../../apps/desktop/src/features/terminal/io/output-stream.test.ts#L104) |
| attach、startLocal 打开时复制整份已知 run 集合 | 入口写成 `const seen = request.type === 'start' ? new Set(this.knownRunKeys) : undefined`。回复处用 `seen?.has(key) === true && panelIntent === this.panelIntent`。只有显式 start 能用此条件重新展开已知实例，仍须留存请求当时的副本。pending、错误、finally 通知和选中顺序均保持。 | 已有用例覆盖回执前折叠及晚 attach 的焦点。其他分支由唯一读点及短路条件推得。[复制处](../../../apps/desktop/src/features/terminal/io/output-stream.ts#L105) · [读取处](../../../apps/desktop/src/features/terminal/io/output-stream.ts#L145) · [焦点测试](../../../apps/desktop/src/features/terminal/io/output-stream.test.ts#L58) |
| Rust 三份“排空槽、取消 token、写 owner”循环 | 抽到持原锁执行的 `state.replace_owner(next)`。activate/clear 无条件执行，deactivate 仅匹配旧 owner 才执行。取消在写新 owner 之前，serial 计数保留。没有变化的包括准入错误优先级、过期断开的效果和各调用点的回复顺序。 | 测试覆盖换 owner、过期断开、容量、clear。同名再次 activate 仍排空，依据现有无条件分支。[实现](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L38) · [测试](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L185) |

B 还给出一个具体反例。把成功接管时的 `show()` 合并到公开 `select()` 会多推进一次 `selectionIntent`，改变可观察状态。三份报告也都保留 catch 中先读取 aborted、再 dispose 的顺序，否则真实打开错误也会被转换成 `null`。[show 与异常分支](../../../apps/desktop/src/features/terminal/io/output-stream.ts#L71) · [select 的副作用](../../../apps/desktop/src/features/terminal/store/session.slice.ts#L34)

### 允许少量开销时，分歧在于优先明确哪一次转移

| 提议者 | 要明确的转移 | 修改前后要看哪里 | 开销与行为边界 |
|---|---|---|---|
| **A、C，完全相同的改法** | 打开请求持有槽 → 把租约移给 pump，或归还槽 | 现在要查 start 的取消/失败/无流分支、attach 的错误分支、pump 的结尾。让不可 Clone 的 `OutputLease` 携带 registry、owner、subscription、serial，Drop 时调用带身份校验的 finish。之后只需看打开函数的 move 和 Drop 的释放条件。 | 每次打开多持有注册表引用和身份字符串。data/ACK 热路径维持原成本。保留主动 detach/换 owner 取消唤醒和“先等补偿 stop、再释放并返回”的顺序。在原本没有运行显式 release 的 future/任务提前销毁路径上会**新增回收行为**，因此归在第三问。[A 的设计](review_a.md#L50) · [C 的设计和锁约束](review_c.md#L46) |
| **仅 B 提出** | 准备发送一帧 → 正在等待该帧 → 已确认、可读下一帧 | 现在要跟踪 begin 的 watch/expected、pump 的 store/send/wait、ACK 的比较和更新。B 建议槽内保存 `Idle` 或 `Awaiting { sequence, ack }`，先登记本帧 oneshot 再发送，匹配 ACK 取走 sender。 | 每个 data/gap 多一次 oneshot 分配和发送前加锁。保留早到 ACK、重复/错序 ACK 的公开 Done、EOF 无 ACK、detach 唤醒。发送与取消还是异步的，真实 Channel 上首帧即获确认及等待中 detach 仍缺组合验证。[B 的设计](review_b.md#L51) · [当前泵](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L143) |

三份报告都想明确同一输出订阅由谁推进。**按具体转移比较，A/C 解决“谁归还槽”，B 解决“谁放行下一帧”**。没有两份相互竞争的槽回收方案，也没有 A 或 C 单独提出的第四项等价精简。

**若只选一项架构改动，建议优先 A/C 的租约析构方案。** 它把归还责任直接绑定在从请求移入 pump 的对象上，并涵盖“begin 已成功、正在 await Core、原生 future 被丢弃”这个现有出口。这个出口从类型与控制流可推得，普通 WebView 取消是否会触发原生 future 销毁未获实机验证。将来验证该设计，最有区分度的两个顺序是 await 中丢弃 guard 后容量可恢复，以及同 owner/id 重用后丢弃旧 guard 仍保留新槽。实现时还须避免在已持 registry 锁时析构 guard。[当前 lease 与 finish](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L113) · [当前 attach 显式收尾](../../../apps/desktop/src-tauri/src/ipc/terminal_requests.rs#L286) · [已有旧 serial 测试](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L200)

## 三、证据强度

我在当前工作树独立复跑了 **32 项现有测试，全部通过**。计数按用例去重。前端 4 个文件共 19 项，桌面 Rust IPC 5 项，terminal 库单测 7 项，双 owner 共享依赖集成测试 1 项。A、B 也报告了这 32 项。C 报告 31 项，其前端集合少一项 NativeBackend 握手测试。[前端输出](../../../apps/desktop/src/features/terminal/io/output-stream.test.ts#L33) · [原生握手替身](../../../apps/desktop/src/shared/backend.test.ts#L12) · [宿主 ACK/serial](../../../apps/desktop/src-tauri/src/ipc/terminal_io.rs#L200) · [Core 游标和 EOF](../../../crates/terminal/src/output.rs#L229) · [双 owner 集成](../../../crates/terminal/tests/lifecycle.rs#L119)

**直接断言**包括结束早于打开回复时不保留 buffer、迟到 attach 不抢焦点、消费者阻塞和回放裁剪、旧 finish 不能删除重用槽、错误序号不会确认当前帧，以及最后一个依赖 owner 离开才释放共享命令。**仅从源码推断**的组合行为包括 detach 早于 begin 后 run 存活、真实 WebView 收到尾帧/closed/Ended 的先后、ACK 长期缺失时宿主仍持槽，以及原生 future 提前销毁时的回收差异。本轮仅新增审查报告，未更改实现或测试。
