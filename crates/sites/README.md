# nooboard-sites

为已构建的静态站点保存独立副本，并通过本机 HTTP 提供访问。调用方提供专用托管目录、站点 ID 和构建产物。导入完成后，修改或移走源目录不影响已部署的内容。无需 Node.js 或外部 HTTP 进程。

## 试运行

在工作区根目录执行以下命令，将最后的路径换成自己的构建目录。示例打印访问地址，按 Ctrl+C 等待服务关闭并清理示例的临时副本。省略 `--port` 由系统分配端口。使用 BrowserRouter 的站点在路径后加 `--spa`。

```sh
cargo run -p nooboard-sites --example serve -- /path/to/dist --port 5211
```

## Core 调用

[Core](../core/README.md#sites-集成) 使用 `prepare_deployment_with_id` 指定新 ID，先保存回收责任再开始导入。独立调用者仍可使用 `prepare_deployment` 自动生成 ID。重复占用的 ID 会收到 `DeploymentConflict`，包括正在准备和删除的副本。导入接纳后仍须等待 `DeploymentTask::wait` 确认文件操作结果。

`deployment_status` 核对索引与磁盘归属，区分准备中、可用、删除中、删除失败和物理缺失。若无法核验则返回错误。不能根据一次列表查询缺项推断文件已经删除。

## 独立调用

```rust,no_run
use nooboard_sites::{Result, RoutingMode, SiteId, SitesOptions, SitesService, StartSite};

# async fn demo() -> Result<()> {
let mut service = SitesService::start(SitesOptions::new("data/sites")).await?;
let sites = service.handle();
let site_id = SiteId::new();
let task = sites.prepare_deployment(site_id, "book/dist").await?;
let copy = task.wait().await?;
let run = sites.start_site(StartSite {
    site_id,
    deployment_id: copy.id,
    port: 0,
    routing: RoutingMode::SinglePageApplication,
}).await?;
println!("http://{}/", run.address);

// 在应用中，以下步骤由下一次明确的发布操作触发。
let next = sites.prepare_deployment(site_id, "book/dist").await?.wait().await?;
// 如需重启后恢复，调用方在此持久化新副本 ID 与站点设置。
sites.activate_deployment(run.id, next.id).await?;
// 确认旧副本没有持久化引用后再回收。
sites.remove_deployment(copy.id).await?;

sites.stop_site(run.id).await?;
service.shutdown().await?;
# Ok(())
# }
```

## 资源归属

- `SitesService` 独占托管根目录。使用启用了 I/O 和时间驱动的 Tokio 运行时。首次启动提供新目录或空目录。服务使用 `.sites.lock` 加锁，清理暂存区中未完成的操作，并扫描已部署内容。启动不会自动打开监听端口。
- `SiteId` 由调用方生成并保存。`DeploymentId` 标识一次成功导入的副本。每个副本在 `public/` 外保存所属站点 ID，服务拒绝跨站点激活。调用方决定哪个副本应在下次启动时生效。可用 `list_deployments` 和 `deployment_info` 核对磁盘内容，损坏的副本单独报告错误。
- `RunId` 标识一次实际监听。每站点同时最多一个运行实例和一个导入任务。端口 0 直接绑定空闲端口，指定端口冲突返回 `PortInUse`。切换副本不更换地址或运行 ID。重启产生新的运行 ID，旧的停止请求不会作用于新实例。
- `Sites` 句柄可以克隆。`snapshot` 和 `subscribe` 提供活动运行实例、导入进度和关闭状态。进度可以合并，结束事件使用有界广播。依赖操作结果时请等待命令回复或 `DeploymentTask::wait`。
- `stop_site` 停止接收新连接，已有连接超过 `drain_timeout` 后强制关闭。停止站点保留文件。`shutdown` 还会取消导入、检查和导出并等待工作任务结束。超时后可再次调用 `shutdown`。释放所有者只请求停止。

## 导入与更新约定

1. 可先调用 `inspect` 获取文件数量、总大小、标题、图标标记及缺失资源提示。入口检查读取 `index.html` 的前 1 MiB，检查直接引用的本地脚本和样式。缺失引用作为提示返回，检查不执行 JavaScript。
2. `prepare_deployment` 接受任务并返回操作 ID 与完成句柄。构建应已完成，复制期间保持源目录稳定。服务要求根目录有普通文件 `index.html`，拒绝链接、特殊文件、非 UTF-8 名称及与托管目录重叠的路径。复制到 `staging/<operation-id>/`，按文件名与大小核对后移入 `deployments/<deployment-id>/`。不对源文件做事务快照或内容哈希校验。
3. 放弃等待不会撤销已接纳的任务。使用 `cancel_deployment(task.id())` 请求取消，再等待最终结果。成功移入部署目录后取消不再生效。
4. 调用方明确激活副本。切换前已开始的请求可以读完旧内容，之后的新请求只查当前副本，即使复用同一个 TCP 连接。已打开的页面若请求过期资源，需要刷新。没有旧文件回退、历史保留策略或回滚流程。
5. `remove_deployment` 拒绝正在服务的副本。删除旧副本时等待已有响应和导出释放引用。删除期间 `list_deployments` 仍列出该 ID，查询详情、新读取和重复删除返回 `Busy`。文件删除成功后 ID 才从索引消失。删除失败保留错误，允许重试。
6. `export_deployment` 只复制公开文件，目标的父目录必须存在，目标目录必须尚未创建。导出失败或取消时，已写入的文件留在目标目录中。重试请指定新目录。只有导入使用的私有暂存目录会在操作中断时自动清理。

## HTTP 约定

仅监听 `127.0.0.1`，接受匹配端口的回环地址或 localhost 作为 Host。每个站点占用独立端口。提供 GET、HEAD、目录入口、MIME 类型、单段 Range 和流式响应，不列目录。

所有资源使用 `Cache-Control: no-cache` 和由部署 ID 与资源路径生成的 ETag。普通 GET 的 `If-None-Match` 匹配时返回 304。只带 `If-Modified-Since` 时返回当前内容，避免同秒更新误命中。`Last-Modified` 仅提供修改时间。部署切换会更新所有资源的 ETag，即使某个文件内容没变也会重新传输。

默认 `Static` 模式适合普通静态页面和 Hash 路由。`SinglePageApplication` 模式额外允许页面导航到不存在的无扩展名路径时返回根入口。有 `Sec-Fetch-Mode` 时要求 `navigate`，否则检查 `Accept: text/html`。`assets/`、`static/` 下的缺失文件及缺失的 JS、CSS 等资源仍返回 404。

托管目录应由此服务独占，外部改写可能使索引或缓存失效。只导入可信的构建产物。服务没有账号验证，本机其他程序也可以访问这些端口。

## 验证

```sh
cargo test -p nooboard-sites --all-targets --locked
cargo test -p nooboard-sites --doc --locked
cargo clippy -p nooboard-sites --all-targets --locked -- -D warnings
```
