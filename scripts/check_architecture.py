"""Check crate boundaries and service implementation constraints."""
import json
from pathlib import Path
import re
import subprocess

metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"], text=True
))
packages = {package["name"]: package for package in metadata["packages"]}
ports = {"nooboard-clipboard", "nooboard-network", "nooboard-storage", "nooboard-identity"}
expected = ports | {"nooboard-core", "nooboard-desktop", "nooboard-terminal", "nooboard-sites"}
assert set(packages) == expected, "unexpected workspace crates"
for name, package in packages.items():
    local = {dep["name"] for dep in package["dependencies"] if dep.get("path")}
    allowed = ports | {"nooboard-terminal", "nooboard-sites"} if name == "nooboard-core" else {"nooboard-core"} if name == "nooboard-desktop" else set()
    assert local == allowed, (name, local)
    if name != "nooboard-desktop":
        assert not any(dep["name"].startswith("tauri") for dep in package["dependencies"]), name

tree = subprocess.check_output(
    ["cargo", "tree", "-p", "nooboard-clipboard", "--target", "all", "--edges", "normal,build", "--prefix", "none", "--locked"],
    text=True,
)
assert not any(line.startswith("arboard ") for line in tree.splitlines()), "clipboard depends on arboard"

# Native drivers own OS operations, not application requests or subscriptions.
clipboard = Path(__file__).resolve().parents[1] / "crates" / "clipboard" / "src"
for source in (clipboard / "backend").rglob("*.rs"):
    code = source.read_text(encoding="utf-8")
    assert "crate::runtime" not in code, f"backend imports runtime: {source}"
    assert not re.search(r"\b(?:mpsc|oneshot|watch)::", code), f"backend owns application channels: {source}"
for source in (clipboard / "formats").rglob("*.rs"):
    code = source.read_text(encoding="utf-8")
    assert "crate::runtime" not in code, f"format code imports runtime: {source}"
    assert "crate::backend" not in code, f"shared format code imports platform backend: {source}"
    assert not re.search(r"\b(?:mpsc|oneshot|watch)::", code), f"format code owns application channels: {source}"

# Storage's public models and message runtime are independent of database drivers.
storage = clipboard.parent.parent / "storage" / "src"
for source in storage.rglob("*.rs"):
    relative = source.relative_to(storage)
    code = source.read_text(encoding="utf-8")
    if relative.parts[:2] != ("backend", "sqlite"):
        assert not re.search(r"\brusqlite\b|\bsha2\b", code), f"SQLite detail outside adapter: {source}"
    if relative.parts[0] in {"model", "runtime"}:
        assert not re.search(r"\b(?:Sqlite|rusqlite)\w*\b|backend::sqlite", code), f"backend detail in shared layer: {source}"
    if relative.parts[0] == "model":
        assert "crate::backend" not in code and "crate::runtime" not in code, f"model imports implementation: {source}"
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::", code), f"model owns channels: {source}"
    if relative.parts[0] == "backend":
        assert "crate::runtime" not in code, f"storage backend imports runtime: {source}"
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::", code), f"storage backend owns application channels: {source}"
assert not (storage / "files.rs").exists(), "storage owns transfer files"
assert not (storage / "secrets.rs").exists(), "storage owns credentials"
storage_deps = packages["nooboard-storage"]["dependencies"]
assert all(dep["optional"] for dep in storage_deps if dep["name"] in {"rusqlite", "sha2"}), "SQLite dependencies must be optional"
assert not any(dep["name"] == "keyring" for dep in storage_deps), "storage depends on keyring"
driverless_tree = subprocess.check_output(
    ["cargo", "tree", "-p", "nooboard-storage", "--no-default-features", "--edges", "normal,build", "--prefix", "none", "--locked"],
    text=True,
)
assert not any(line.startswith(("rusqlite ", "libsqlite3-sys ", "sha2 ", "keyring ")) for line in driverless_tree.splitlines()), "driverless storage includes a database driver"
# Network exposes one facade; feature runtimes and transport drivers remain private.
network = clipboard.parent.parent / "network" / "src"
root_code = (network / "lib.rs").read_text(encoding="utf-8")
assert not re.search(r"^pub(?:\([^)]*\))? mod\b", root_code, re.M), "network exports an implementation module"
assert re.findall(r"^pub use (.*);$", root_code, re.M) == ["api::*"], "network bypasses its API facade"
api_code = (network / "api.rs").read_text(encoding="utf-8")
for public_type in ("NetworkService", "Network", "NetworkEvents"):
    assert re.search(rf"^pub struct {public_type}\s*\{{", api_code, re.M), f"{public_type} must be defined at the public boundary"
assert not re.search(r"\b(?:rustls|keyring|mdns_sd|if_addrs)::|(?:std|tokio)::fs", api_code), "network API performs driver work"
assert not re.search(r"\b(?:Connection|TlsConfig|Message|Endpoint|Control)\b", api_code), "network API exposes internal handles or packets"
for source in network.rglob("*.rs"):
    relative = source.relative_to(network)
    code = source.read_text(encoding="utf-8")
    assert "keyring::" not in code, f"network owns credentials: {source}"
    if source.name == "model.rs":
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::|\bruntime::|\bprotocol::", code), f"network model owns runtime/protocol implementation: {source}"
        assert not re.search(r"(?:std|tokio)::fs|\b(?:rustls|keyring|mdns_sd|if_addrs)::", code), f"network model performs driver work: {source}"
    if relative.parts[:2] == ("transfer", "files"):
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::|crate::(?:runtime|connections)", code), f"file operations own network scheduling: {source}"
network_deps = packages["nooboard-network"]["dependencies"]
assert not any(dep["name"] in {"keyring", "nooboard-identity"} for dep in network_deps), "network depends on identity storage/service"
assert not any(dep["name"] == "rcgen" and dep["kind"] != "dev" for dep in network_deps), "network generates private identity keys"
assert not (network / "identity").exists(), "old network identity implementation remains"
# The identity facade exports capabilities, while private keys and native credentials stay in its backend.
identity = clipboard.parent.parent / "identity" / "src"
identity_root = (identity / "lib.rs").read_text(encoding="utf-8")
assert not re.search(r"^pub(?:\([^)]*\))? mod\b", identity_root, re.M), "identity exports implementation modules"
assert re.findall(r"^pub use (.*);$", identity_root, re.M) == ["api::*"], "identity bypasses its API facade"
identity_api = (identity / "api.rs").read_text(encoding="utf-8")
for public_type in ("IdentityService", "Identity"):
    assert re.search(rf"^pub struct {public_type}\s*\{{", identity_api, re.M), f"{public_type} must be at the public boundary"
for source in identity.rglob("*.rs"):
    relative = source.relative_to(identity)
    code = source.read_text(encoding="utf-8")
    if relative.parts[0] != "backend":
        assert not re.search(r"\b(?:rustls|rcgen|keyring|hkdf|chacha20poly1305|sha2|libc)::|(?:std|tokio)::fs", code), f"identity driver outside backend: {source}"
    if "keyring::" in code:
        assert relative.parts[:2] == ("backend", "credentials"), f"identity credentials outside storage adapter: {source}"
    if relative.parts[0] == "backend":
        assert "crate::runtime" not in code, f"identity backend imports scheduler: {source}"
identity_deps = packages["nooboard-identity"]["dependencies"]
assert all(dep["optional"] for dep in identity_deps if dep["name"] == "keyring"), "identity native credentials must be optional"
# Terminal has its own facade and drivers; Core only composes its public boundary.
terminal = clipboard.parent.parent / "terminal" / "src"
terminal_root = (terminal / "lib.rs").read_text(encoding="utf-8")
assert not re.search(r"^pub(?:\([^)]*\))? mod\b", terminal_root, re.M), "terminal exports an implementation module"
assert re.findall(r"^pub use (.*);$", terminal_root, re.M) == ["api::*"], "terminal bypasses its API facade"
terminal_api = (terminal / "api.rs").read_text(encoding="utf-8")
for public_type in ("TerminalService", "Terminal"):
    assert re.search(rf"^pub struct {public_type}\s*\{{", terminal_api, re.M), f"{public_type} must be defined at the public boundary"
assert not re.search(r"\b(?:russh|russh_sftp|portable_pty|libc|windows_sys)::|(?:std|tokio)::fs", terminal_api), "terminal API performs driver work"
for source in terminal.rglob("*.rs"):
    relative = source.relative_to(terminal)
    code = source.read_text(encoding="utf-8")
    if relative.parts[0] != "backend":
        assert not re.search(r"\b(?:russh|russh_sftp|portable_pty|libc|windows_sys)::", code), f"terminal driver outside backend: {source}"
    if relative.parts[0] == "model":
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::|crate::(?:backend|runtime)", code), f"terminal model owns implementation: {source}"
    if relative.parts[0] == "backend":
        assert "crate::runtime" not in code, f"terminal backend imports scheduler: {source}"
assert not any(dep["name"] == "keyring" for dep in packages["nooboard-terminal"]["dependencies"]), "terminal owns credential storage"
# Sites is standalone. The public API and scheduler never handle files or HTTP requests.
sites = clipboard.parent.parent / "sites" / "src"
sites_root = (sites / "lib.rs").read_text(encoding="utf-8")
assert not re.search(r"^pub(?:\([^)]*\))? mod\b", sites_root, re.M), "sites exports implementation modules"
assert re.findall(r"^pub use (.*);$", sites_root, re.M) == ["api::*"], "sites bypasses API facade"
sites_api = (sites / "api.rs").read_text(encoding="utf-8")
for public_type in ("SitesService", "Sites"):
    assert re.search(rf"^pub struct {public_type}\s*\{{", sites_api, re.M), f"{public_type} must be at the public boundary"
for source in sites.rglob("*.rs"):
    relative = source.relative_to(sites)
    code = source.read_text(encoding="utf-8")
    if relative.parts[0] == "model":
        assert not re.search(r"\b(?:tokio|tokio_util|backend|runtime|subscription)::", code), f"sites model imports implementation: {source}"
    if relative.parts[0] == "backend":
        assert not re.search(r"\b(?:runtime|subscription)::", code), f"sites backend imports scheduler: {source}"
    else:
        assert not re.search(r"\b(?:fs|TcpListener|TcpStream|walkdir|dom_query)::", code), f"sites driver outside backend: {source}"
    if relative.parts[:2] != ("backend", "http"):
        assert not re.search(r"\b(?:hyper|hyper_util|tower_http|http_body_util)::", code), f"HTTP detail outside sites HTTP backend: {source}"

# Core owns application workflows, never a second transport or database implementation.
core = clipboard.parent.parent / "core" / "src"
core_root = (core / "lib.rs").read_text(encoding="utf-8")
assert not re.search(r"^pub(?:\([^)]*\))? mod\b", core_root, re.M), "core exports an implementation module"
assert re.findall(r"^pub use (.*);$", core_root, re.M) == ["api::*"], "core bypasses API facade"
for obsolete in ("app.rs", "bootstrap.rs", "link", "content_transfer", "transfers.rs", "runtime", "devices", "sync", "history", "snapshot", "identity.rs", "ports.rs"):
    assert not any((core / obsolete).rglob("*.rs")) if (core / obsolete).is_dir() else not (core / obsolete).exists(), f"obsolete core implementation: {obsolete}"
for source in core.rglob("*.rs"):
    relative = source.relative_to(core)
    code = source.read_text(encoding="utf-8")
    assert not re.search(r"nooboard_network::(?:pairing|discovery|transport|protocol|identity|local)::", code), f"core imports network implementation: {source}"
    assert not re.search(r"\b(?:rusqlite|rustls|keyring|mdns_sd|if_addrs)::", code), f"driver work in core: {source}"
    if relative.parts[0] != "tests" and source.name != "diagnostics.rs":
        assert not re.search(r"\b(?:TcpListener|TcpStream|TlsConfig|SecretStore|Database)\s*::", code), f"transport/database ownership in core: {source}"
    if source.name == "model.rs":
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::|crate::runtime", code), f"model owns runtime channels: {source}"
    if "self.clipboard.write_content(" in code:
        assert relative.as_posix() == "features/clipboard/application/apply.rs", f"clipboard write outside application queue: {source}"

# Core's feature policy/application layers depend on ports and value contracts only.
for source in (core / "features").rglob("*.rs"):
    relative = source.relative_to(core / "features")
    production = source.read_text(encoding="utf-8").split("#[cfg(test)]", 1)[0]
    if len(relative.parts) > 1 and relative.parts[1] in {"domain", "application", "ports"}:
        assert not re.search(r"\bnooboard_\w+::", production), f"service dependency outside Core adapter: {source}"
        assert not re.search(r"\badapters::|crate::app::|(?:std|tokio)::fs::|tokio::net::|std::net::(?:Tcp|Udp|ToSocketAddrs)", production), f"outer-layer operation in Core feature: {source}"
    if len(relative.parts) > 1 and relative.parts[1] == "domain":
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::|\bapplication::|\bports::", production), f"runtime dependency in Core domain: {source}"
# Configuration follows the same dependency direction as the features.
for source in (core / "configuration").rglob("*.rs"):
    relative = source.relative_to(core / "configuration")
    production = source.read_text(encoding="utf-8").split("#[cfg(test)]", 1)[0]
    if relative.parts[0] in {"domain", "application", "ports"}:
        assert not re.search(r"\bnooboard_\w+::|\badapters::|crate::app::|(?:std|tokio)::fs::|tokio::net::|std::net::(?:Tcp|Udp|ToSocketAddrs)", production), f"outer dependency in configuration: {source}"
    if relative.parts[0] == "domain":
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::|\bapplication::|\bports::", production), f"runtime dependency in configuration domain: {source}"
# Core may parse imported SSH keys, but never implement an SSH transport.
for source in core.rglob("*.rs"):
    relative = source.relative_to(core).as_posix()
    if relative.startswith("tests/"):
        continue
    code = source.read_text(encoding="utf-8")
    if "russh::" in code:
        assert relative == "features/terminal/adapters/keys.rs", f"SSH library outside key import adapter: {source}"
        assert not re.search(r"russh::(?:client|server)::", code), f"Core implements SSH transport: {source}"

for source in (core / "contracts").rglob("*.rs"):
    code = source.read_text(encoding="utf-8")
    assert not re.search(r"\b(?:(?:Network|Clipboard|Storage|Identity|Terminal|Sites)(?:Service)?|DeploymentTask)\b", code), f"service handle in value contracts: {source}"

# Desktop composition, IPC and native feature implementation have explicit boundaries.
desktop = core.parent.parent.parent / "apps" / "desktop" / "src-tauri" / "src"
for obsolete in ("host", "desktop", "ipc/dto.rs", "ipc/snapshot.rs", "ipc/commands"):
    assert not (desktop / obsolete).exists(), f"obsolete desktop implementation: {obsolete}"
for source in desktop.rglob("*.rs"):
    relative = source.relative_to(desktop)
    production = source.read_text(encoding="utf-8").split("#[cfg(test)]", 1)[0]
    if relative.parts[0] == "features" and source.name in {"domain.rs", "application.rs", "ports.rs"}:
        assert not re.search(r"\b(?:tauri|tauri_plugin_os|rfd|nooboard_core)::|crate::(?:app|ipc)::|\badapters::|(?:std|tokio)::fs::", production), f"outer dependency in desktop feature: {source}"
    if relative.parts[0] == "features" and source.name == "domain.rs":
        assert not re.search(r"\b(?:mpsc|oneshot|watch)::|\bapplication::|\bports::", production), f"runtime in desktop domain: {source}"
    if relative.parts[:2] == ("ipc", "contracts"):
        assert not re.search(r"\b(?:tauri|nooboard_core)::|\bapplication::|\badapters::", production), f"implementation in IPC contract: {source}"
    if relative.parts[:2] in {("ipc", "mapping"), ("ipc", "routes")} or relative.as_posix() == "ipc/router.rs":
        assert not re.search(r"\b(?:tauri|rfd)::|(?:std|tokio)::fs::", production), f"native work inside IPC conversion/dispatch: {source}"
    if re.search(r"\.(?:try_)?state::<", production):
        assert relative.as_posix() == "app/events.rs", f"global Tauri state lookup outside event ingress: {source}"
    if re.search(r"\b(?:AppService|diagnostics::Diagnostics)::start", production):
        assert relative.as_posix() == "app/adapters/core.rs", f"Core startup outside composition adapter: {source}"

print("Architecture constraints passed.")
