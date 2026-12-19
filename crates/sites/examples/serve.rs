//! cargo run -p nooboard-sites --example serve -- /path/to/dist --port 5211 --spa
use nooboard_sites::{RoutingMode, SiteId, SitesOptions, SitesService, StartSite};
use std::{env, error::Error, path::PathBuf};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let source = PathBuf::from(
        args.next()
            .ok_or("usage: serve <dist> [--port PORT] [--spa]")?,
    );
    let mut port = 0;
    let mut routing = RoutingMode::Static;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--port") => {
                port = args
                    .next()
                    .ok_or("missing port")?
                    .to_string_lossy()
                    .parse()?
            }
            Some("--spa") => routing = RoutingMode::SinglePageApplication,
            _ => return Err("usage: serve <dist> [--port PORT] [--spa]".into()),
        }
    }

    let repository = tempfile::tempdir()?;
    let mut service = SitesService::start(SitesOptions::new(repository.path())).await?;
    let sites = service.handle();
    let result = async {
        let site_id = SiteId::new();
        let copy = sites
            .prepare_deployment(site_id, source)
            .await?
            .wait()
            .await?;
        for path in &copy.inspection.missing_assets {
            eprintln!("Missing entry asset: {path}");
        }
        let run = sites
            .start_site(StartSite {
                site_id,
                deployment_id: copy.id,
                port,
                routing,
            })
            .await?;
        println!("http://{}/", run.address);
        tokio::signal::ctrl_c().await?;
        Ok::<_, Box<dyn Error>>(())
    }
    .await;
    service.shutdown().await?;
    result
}
