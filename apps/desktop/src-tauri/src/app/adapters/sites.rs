use std::net::{Ipv4Addr, SocketAddr};

/// The address comes from the actual Core listener, never from a UI string.
pub async fn open(address: SocketAddr) -> std::io::Result<()> {
    if address.ip() != Ipv4Addr::LOCALHOST || address.port() == 0 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    tokio::task::spawn_blocking(move || {
        #[cfg(target_os = "macos")]
        let mut command = std::process::Command::new("/usr/bin/open");
        #[cfg(windows)]
        let mut command = {
            let mut c = std::process::Command::new("rundll32.exe");
            c.arg("url.dll,FileProtocolHandler");
            c
        };
        #[cfg(not(any(target_os = "macos", windows)))]
        let mut command = std::process::Command::new("xdg-open");
        let mut child = command.arg(format!("http://{address}/")).spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    })
    .await?
}
