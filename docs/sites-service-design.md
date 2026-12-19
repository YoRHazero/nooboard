# Sites Service 目录与职责

第一阶段已实现独立的 [nooboard-sites](../crates/sites/README.md)，示例和测试可直接调用。第二阶段已接入 Core，参见[独立库审查](reviews/sites/summary.md)和[Phase 2 接入设计](sites-core-design.md)。调用方提供已构建的静态目录，Sites 复制并托管内容。部署成功后，移动或删除源目录不影响访问。更新由调用方显式发起。

每个站点只有一份生效的部署。第一版不提供版本历史、回滚、旧资源回退或过渡期计时器，也不构建项目、启动 Node.js 或监听源目录变化。

## 第一阶段的代码目录

沿用 [Terminal 的公开入口](../crates/terminal/src/lib.rs)和[服务所有权约定](../crates/terminal/src/api.rs)。以下列出主要模块。

```text
crates/sites/
├── Cargo.toml
├── README.md                     调用示例、服务契约、限制
├── src/
│   ├── lib.rs                    声明私有模块，仅 pub use api::*
│   ├── api.rs                    SitesService 所有者、可克隆的 Sites 句柄
│   ├── options.rs                托管根目录、队列容量、关闭超时
│   ├── subscription.rs           快照订阅、结束事件
│   ├── model/
│   │   ├── mod.rs
│   │   ├── ids.rs                SiteId、DeploymentId、RunId、OperationId
│   │   ├── deployment.rs         检查结果、部署信息、复制进度
│   │   ├── run.rs                启动参数、路由模式、运行状态和结果
│   │   └── error.rs              公开错误类型
│   ├── runtime/
│   │   ├── mod.rs                请求队列、任务调度、状态发布
│   │   ├── catalog.rs            已部署副本的索引、归属检查和损坏记录
│   │   ├── deployments.rs        准备、取消、激活、回收的时序
│   │   ├── runs.rs               运行实例、启动和停止、端口冲突
│   │   └── lifecycle.rs          停止接收请求、等待任务和关闭服务
│   └── backend/
│       ├── mod.rs                运行时与底层任务之间的私有接口
│       ├── deployment.rs         当前部署的共享引用与单次读取的生命周期
│       ├── files/
│       │   ├── mod.rs            托管目录布局、按 ID 打开和删除副本
│       │   ├── inspect.rs        入口、路径、文件类型、大小检查
│       │   └── copy.rs           暂存、复制、校验、完成部署和导出
│       └── http/
│           ├── mod.rs            绑定监听地址、服务请求、停止监听
│           ├── routing.rs        路径限制、目录入口、SPA 回退
│           └── response.rs       MIME、条件缓存、Range、流式响应
├── examples/serve.rs             从临时托管根目录运行独立示例
└── tests/
    ├── support/mod.rs            临时站点、回环 HTTP 客户端
    ├── deployment.rs             副本独立性、取消、失败清理、重新打开
    ├── serving.rs                路由、请求方法、缓存、分段响应、目录隔离
    ├── redeploy.rs               切换期间的请求、失败保留、旧副本回收
    └── lifecycle.rs              多站点、端口冲突、停止和退出
```

### 各层如何协作

- `api` 接收请求并返回结果。`SitesService` 持有后台任务并负责显式关闭。`Sites` 句柄可以克隆，释放订阅不停止站点。公开类型不暴露 HTTP 库或底层文件句柄。
- `model` 只放值类型与约束。`runtime` 负责同一站点上的操作互斥、任务取消和状态变更。部署进度和 HTTP 运行状态分开表示。调用方通过操作回复确认结果，订阅可以错过中间进度。
- `backend/files` 执行文件操作，输入源路径只用于本次检查和复制。`backend/http` 只从获准读取的部署目录提供内容，默认监听 `127.0.0.1`。端口通过实际绑定取得，指定端口冲突时返回错误。
- `backend/deployment.rs` 封装两边共享的部署引用。`runtime` 决定何时切换，HTTP 请求只读取一次当前引用，并持有到响应体传完或被丢弃。底层任务不反向调用 `runtime`。

## 托管数据与重新部署

调用方为服务指定专用、独占的托管根目录。源码仓库和用户的 `dist` 都不承担运行数据的保存职责。

```text
<sites-root>/
├── staging/<operation-id>/             复制中的内容，HTTP 不可见
└── deployments/<deployment-id>/
    ├── site-id                          所属站点 ID，不对外提供
    └── public/                          已完成的只读副本
```

`SiteId` 标识逻辑站点，`DeploymentId` 标识一份完整副本，`RunId` 标识一次监听，`OperationId` 标识一次操作。更新运行中站点时，站点 ID、运行 ID 和监听端口保持不变。停止服务释放监听，已部署的内容保留。

1. 将源目录复制到暂存区。检查完成后，在同一文件系统内将它移入独立的部署目录。失败或取消只清理本次暂存内容。
2. 调用方确认新部署后，运行中的站点一次性切换当前引用。每个请求使用它获取引用时的部署。同一连接上的下一次请求也要重新获取引用。
3. 切换前已开始的下载可继续读旧副本。切换后请求旧文件名时，只查新副本。缺失的 JS、CSS 等资源返回 404，SPA 回退只处理页面导航。旧标签页可能需要刷新。
4. 调用方确认旧副本已无配置引用后，索引将其标为 `Removing`，阻止新读取并等待已有响应和导出结束。重复删除返回 `Busy`。磁盘删除成功后才移除条目，失败记为 `Failed` 并允许重试。服务重启时不能仅凭某个副本没有运行实例就删除它。

导出直接写入新的用户目录，操作失败或取消时保留部分文件。导入的私有暂存区仍自动清理。HTTP 缓存按部署和资源路径生成的 ETag 校验，单独的修改日期不会触发 304。

## 工作区与 Core 接入

第一阶段将 `crates/sites` 加入根 [Cargo.toml](../Cargo.toml) 的 `members` 和 `default-members`，继承工作区版本与 lint 配置，更新锁文件。[架构检查](../scripts/check_architecture.py) 对工作区成员和本地依赖做精确匹配。第二阶段更新了 Core 的精确依赖集合和契约检查。Sites 不依赖其他工作区 crate 或 Tauri。

Core 接入沿用 [Core 的 feature 结构](../crates/core/README.md) 和[桌面架构](../apps/desktop/ARCHITECTURE.md)。

| 位置 | 接入职责 |
| --- | --- |
| `crates/core/src/contracts/sites.rs` | 复用公开 ID、状态与错误等值类型 |
| `crates/core/src/features/sites/{domain,application,ports,adapters}/` | 站点配置、自动启动策略、端口配置去重、发布流程。适配器连接 Sites 和 Storage |
| `crates/core/src/app/` | 装配服务、聚合状态、协调退出 |
| `apps/desktop/src-tauri/src/` | 注入应用数据目录，管理原生目录选择，转换 IPC，调用默认浏览器 |
| `apps/desktop/src/features/sites/` | 站点书架、搜索、部署表单、进度与操作反馈 |

Core 负责持久化站点与部署 ID 的映射。运行中的 Sites 只持有实际服务的引用。Core 在同一站点内串行处理准备副本、保存配置、切换运行实例和释放旧副本。若保存后切换失败，保留仍在使用的副本并重试应用已保存配置。停用站点只更新配置，下次启动直接使用新副本。无需另存一份磁盘上的 `current` 指针。

## 首轮验收

独立测试使用临时目录和实际绑定的回环端口。重点验证删除源目录后仍可访问、失败更新不影响当前站点、切换过程中旧下载能完成且新请求取不到旧文件、停止后端口可重新绑定。慢响应测试在首段发送后显式暂停，切换后再继续，避免依靠固定时长的等待。

运行 `python3 scripts/check_architecture.py`、`cargo test -p nooboard-sites --all-targets --locked` 和 `cargo clippy -p nooboard-sites --all-targets --locked -- -D warnings`。
