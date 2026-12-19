# Sites 独立库接入前审查

初次审查对象为尚未接入 Core 的 [nooboard-sites](../../../crates/sites/README.md)。下表记录初次审查时的行为，后文分别说明复现过程和修复结果。[Phase 2 设计](../../sites-core-design.md)描述接入时需要满足的契约。

**进展**　S1、S2、S4 已修复并补充回归测试。保留现有目录分层和单请求持有部署引用的做法。S3 的登记策略和 S5 的关闭顺序已在 Core 接入阶段实现。

| 编号 | 影响 | 验证范围 | 归属 |
| --- | --- | --- | --- |
| S1 | 导出失败或取消时可能删除其他写入者的文件 | 两个清理守卫单元实验 | Sites 文件后端 |
| S2 | 第二次删除收到 `NotFound`，第一次删除随后仍可失败 | 公开接口，固定文件线程执行顺序 | Sites 调度与 Core 回收 |
| S3 | 调用方丢失导入回复后，重启仍有未登记副本 | 公开接口，丢弃回复后正常重启 | Sites 导入接口与 Core 持久化 |
| S4 | 仅携带修改日期的客户端可能继续使用旧入口 | 响应函数，固定相同的修改时间 | Sites HTTP |
| S5 | 停机若先等回收再关监听，慢请求可以阻止退出 | 代码追踪，未做整应用故障注入 | Core 关闭顺序 |

## S1　导出目录清理越过了文件所有权边界

初版导出流程直接在用户指定的最终目录下写文件。这个目录和私有暂存目录共用 `PendingDirectory`。操作未提交时，析构函数对保存的路径执行递归删除，并丢弃清理错误。

在临时目录中创建守卫后，分别模拟以下两种并发写入，再丢弃守卫以触发失败清理。

1. 另一个写入者向新建的导出目录添加文件。该文件也被删除。
2. 把原目录改名，在原路径新建目录并放入另一份文件。清理后替代目录消失，原目录仍留在改名后的位置。

这个实验直接调用清理守卫，没有模拟 Finder 或完整的导出竞态。导出开始前目标已存在时，现有 `create_dir` 会拒绝覆盖，这条保护仍然有效。

**已修复**　[文件复制后端](../../../crates/sites/src/backend/files/copy.rs)只为导入的私有暂存区创建清理守卫。外部导出直接写新目录，失败或取消时保留部分文件。回归测试在写完第一个文件后模拟其他写入者添加笔记并取消复制，验证两份文件均保留。另有测试确认取消导入仍清理暂存区。

## S2　移出内存索引早于物理删除完成

初版 `Manager::remove` 先调用 `catalog.take`，再等待旧读取者释放和文件系统删除。失败后才将错误记录放回索引。此时拒绝新读取是正确的，问题在于查询缺失也可能表示仍在删除。

复现时使用单个阻塞工作线程。成功导入一个副本后，先用通道让工作线程暂停，再异步发起第一次删除。等列表不再显示该 ID 时确认文件仍存在，第二次删除返回 `NotFound`。在临时测试目录内把待删目录移走并放入同名普通文件，释放工作线程。第一次删除返回 `InvalidPath`，列表中重新出现该 ID。

**已修复**　[Catalog](../../../crates/sites/src/runtime/catalog.rs) 将副本标为 `Removing`，直到文件删除成功才移除条目。重复删除、查询详情和导出返回 `Busy`，失败后保留错误并可重试。[并发测试](../../../crates/sites/tests/deployment.rs)在文件线程暂停期间检查这些行为。Core 仍需等待可靠回复后再清除回收记录。

## S3　复制成功与调用方登记之间存在中断窗口

[复制后端](../../../crates/sites/src/backend/files/copy.rs#L69)在完成检查后才生成 `DeploymentId`。调用方最先得到的是 [OperationId](../../../crates/sites/src/subscription.rs#L78)。[运行时](../../../crates/sites/src/runtime/deployments.rs#L76)登记完整副本后才发布事件、回复完成句柄。

实验先保留 A，再为同一站点提交 B，立即释放 B 的完成句柄。用事件确认实验中的 B 已经完成，关闭服务并重新打开。两个副本都存在。事件在这里仅用于同步测试。该行为符合独立库的约定，无法从中推断哪个副本应由应用选用。实验没有模拟断电。

**已接入**　[Core 发布流程](../../../crates/core/src/features/sites/application/deployment.rs)在复制前持久化目标 ID，使用指定 ID 的导入接口贯穿准备、提交与恢复。配置分别记录已选副本与回收责任。启动时不能靠最新时间、目录顺序或当前运行实例决定删除哪些副本。

## S4　同一秒内重新部署时，日期校验可能误命中

初版 HTTP 响应使用部署 ID 与文件路径生成 ETag。请求没有 ETag 条件时，静态文件服务按修改时间判断。

实验把两个不同内容的 `index.html` 副本的修改时间设为同一个秒值。在 A 切到 B 后，单独携带 A 的 `If-Modified-Since` 返回 304。单独携带 A 的 `If-None-Match` 返回 200 和 B 的正文。已有[切换集成测试](../../../crates/sites/tests/redeploy.rs)覆盖两项同时出现时 ETag 优先的情形。

**已修复**　[响应层](../../../crates/sites/src/backend/http/response.rs)对所有文件统一执行 ETag 验证，仅日期条件不再触发 304。[同秒测试](../../../crates/sites/src/backend/http/response/tests.rs)将两个副本的文件时间设在同一秒的第 100 和第 900 毫秒，覆盖入口、SPA 回退及同名脚本。[回环 HTTP 测试](../../../crates/sites/tests/serving.rs)验证匹配的 ETag 仍返回 304。

## S5　关停需要先解除可能互相等待的操作

[旧副本回收](../../../crates/sites/src/backend/deployment.rs)等待读取引用释放。[HTTP 连接](../../../crates/sites/src/backend/http/mod.rs)在收到停止后才开始计算排空超时。若 Core 先等待回收任务返回再请求 Sites 关闭，未读完的旧响应可能一直持有引用。

**已接入**　[关停协调器](../../../crates/core/src/features/sites/application/service.rs)先停止接收新业务，发出服务关闭信号并保持协调器处理回复，再等待文件与连接退出。保留 Storage 到可靠回复和已发出的写入处理完毕。超时继续持有服务所有者。[应用测试](../../../crates/core/src/tests/sites.rs)固定住一个旧响应，在回收等待期间触发应用关闭，验证端口释放和重启后的回收结果。

## 可以沿用的边界与验证依据

- [公开入口](../../../crates/sites/src/lib.rs)只导出 API。检查、复制和实际删除都在文件后端，HTTP 响应通过部署引用和文件索引读取资源。删除状态转换集中在 Catalog，调度层负责安排任务和发送结果。
- [发布器](../../../crates/sites/src/subscription.rs#L54)使用 watch 和有界广播。Core 适配器只在同步代码中借用快照，避免在持有读引用时等待需要发布新快照才能完成的命令。提交、删除和重试都以具体操作回复为准。
- [HTTP 响应体测试](../../../crates/sites/src/backend/http/response/tests.rs)验证单次响应持有副本引用。[同连接切换测试](../../../crates/sites/tests/redeploy.rs)验证后续新请求只读取新副本。无需增加浏览器会话跟踪或历史版本。
- [运行实例](../../../crates/sites/src/runtime/runs.rs)通过 RunId 操作，能防止旧停止请求停止新实例。Core 应保留这一身份校验。
- [服务关闭](../../../crates/sites/src/api.rs#L59)超时保留任务。[生命周期测试](../../../crates/sites/tests/lifecycle.rs)覆盖超时重试、独占锁和订阅关闭。Core 仍需对自己的配置提交和关停顺序负责。
- 在 macOS 上使用仓库固定的 Rust 1.93.0 运行 `cargo test -p nooboard-sites --all-targets --locked`。初次审查时原有 17 项全部通过，另在临时复制的 crate 中进行了 5 个定向实验。修复后 20 项测试全部通过。后续 Core 集成另有回归用例。尚未实机验证 Windows、Linux 或真实断电。
