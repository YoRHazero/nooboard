use crate::{
    app::adapters::sites::open,
    features::file_selection::application::FileSelection,
    ipc::{
        contracts::*,
        errors::{self, UiError, ui},
    },
};
use nooboard_core::{
    Error,
    sites::{CreateSite, RoutingMode, SitePatch, SitesError, SitesWorkspace},
};
use std::str::FromStr;

fn id<T: FromStr>(value: &str) -> Result<T, UiError> {
    value.parse().map_err(|_| ui("siteMissing"))
}

fn problem(error: Error) -> UiError {
    let code = match error {
        Error::Sites(SitesError::PortInUse(_)) => "portInUse",
        Error::Sites(SitesError::MissingEntry) => "siteEntry",
        Error::Sites(SitesError::InvalidPath | SitesError::Overlap) => "sitePath",
        Error::Sites(SitesError::Cancelled) => "siteCancelled",
        Error::Sites(SitesError::SourceChanged) => "siteChanged",
        Error::Busy | Error::Sites(SitesError::Busy) => "siteBusy",
        Error::Sites(SitesError::NotFound) | Error::NotFound => "siteMissing",
        Error::Sites(SitesError::Io(ref e)) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            "siteExists"
        }
        Error::Sites(SitesError::Io(_)) => "siteIo",
        Error::Configuration => "siteConfig",
        Error::SitesUnavailable => "siteUnavailable",
        Error::SitesUnconfirmed => "siteUnconfirmed",
        _ => return errors::core(error),
    };
    ui(code)
}

fn routing(spa: bool) -> RoutingMode {
    if spa {
        RoutingMode::SinglePageApplication
    } else {
        RoutingMode::Static
    }
}
fn description(text: String) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}
fn export_name(folder: &str) -> Result<&str, UiError> {
    let folder = folder.trim();
    if matches!(folder, "" | "." | "..")
        || folder.contains(['/', '\\', ':'])
        || folder.chars().any(char::is_control)
    {
        return Err(ui("siteFolder"));
    }
    Ok(folder)
}

pub async fn run(
    files: &FileSelection,
    workspace: SitesWorkspace,
    action: SiteAction,
) -> Result<SiteResult, UiError> {
    match action {
        SiteAction::Pick => {
            let Some(path) = files.site_directory().await.map_err(errors::desktop)? else {
                return Ok(SiteResult::Dismissed);
            };
            let info = workspace.inspect(&path).await.map_err(problem)?;
            let folder = path
                .file_name()
                .ok_or_else(|| ui("sitePath"))?
                .to_string_lossy()
                .into_owned();
            let token = files.stage_site(path);
            return Ok(SiteResult::Selected(SiteSource {
                token,
                folder,
                title: info.title,
                files: info.file_count.to_string(),
                bytes: info.total_bytes.to_string(),
                missing: info.missing_assets,
            }));
        }
        SiteAction::Discard { token } => {
            let _ = files.take_site(&token);
        }
        SiteAction::Create {
            token,
            settings: s,
            start_now,
        } => {
            let source = files.take_site(&token).map_err(|_| ui("siteSelection"))?;
            return workspace
                .create_site(CreateSite {
                    name: s.name,
                    description: description(s.description),
                    port: s.port,
                    routing: routing(s.spa),
                    auto_start: s.auto_start,
                    source,
                    start_now,
                })
                .await
                .map(Into::into)
                .map_err(problem);
        }
        SiteAction::Update { site, settings: s } => {
            return workspace
                .update_site(
                    id(&site)?,
                    SitePatch {
                        name: Some(s.name),
                        description: Some(description(s.description)),
                        port: Some(s.port),
                        routing: Some(routing(s.spa)),
                        auto_start: Some(s.auto_start),
                    },
                )
                .await
                .map(Into::into)
                .map_err(problem);
        }
        SiteAction::Redeploy { site, token } => {
            let source = files.take_site(&token).map_err(|_| ui("siteSelection"))?;
            return workspace
                .redeploy(id(&site)?, source)
                .await
                .map(Into::into)
                .map_err(problem);
        }
        SiteAction::Start { site } => {
            workspace.start_site(id(&site)?).await.map_err(problem)?;
        }
        SiteAction::Open { site } => {
            let site_id = id(&site)?;
            // Opening the live copy must not trigger activation or block on a redeploy.
            let run = match workspace
                .snapshot()
                .sites
                .into_iter()
                .find(|view| view.config.id == site_id)
                .and_then(|view| view.run)
            {
                Some(run) if run.state == nooboard_core::sites::RunState::Stopping => {
                    return Err(ui("siteBusy"));
                }
                Some(run) => run,
                None => workspace.start_site(site_id).await.map_err(problem)?,
            };
            open(run.address).await.map_err(|_| ui("siteBrowser"))?;
        }
        SiteAction::Stop { run } => workspace.stop_site(id(&run)?).await.map_err(problem)?,
        SiteAction::Cancel { operation } => workspace
            .cancel_deployment(id(&operation)?)
            .await
            .map_err(problem)?,
        SiteAction::Delete { site } => {
            return workspace
                .delete_site(id(&site)?)
                .await
                .map(Into::into)
                .map_err(problem);
        }
        SiteAction::Export { site, folder } => {
            let folder = export_name(&folder)?;
            let Some(parent) = files.site_directory().await.map_err(errors::desktop)? else {
                return Ok(SiteResult::Dismissed);
            };
            workspace
                .export_site(id(&site)?, parent.join(folder))
                .await
                .map_err(problem)?;
        }
        SiteAction::Retry => workspace.retry_pending().await.map_err(problem)?,
    }
    Ok(SiteResult::Done)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn create_matches_the_generated_wire_shape() {
        let action = serde_json::from_str::<SiteAction>(
            r#"{"type":"create","data":{"token":"site-1","settings":{"name":"Bayes","description":"","spa":true,"autoStart":false},"startNow":true}}"#
        ).unwrap();
        assert!(matches!(
            action,
            SiteAction::Create {
                start_now: true,
                settings: SiteSettings {
                    spa: true,
                    auto_start: false,
                    ..
                },
                ..
            }
        ));
    }

    #[test]
    fn native_selection_cannot_be_replaced_by_a_path_or_url() {
        for value in [
            r#"{"type":"pick","data":{"source":"/tmp"}}"#,
            r#"{"type":"open","data":{"site":"s","url":"http://example.org"}}"#,
            r#"{"type":"redeploy","data":{"site":"s","token":"a","path":"."}}"#,
        ] {
            assert!(serde_json::from_str::<SiteAction>(value).is_err());
        }
        for name in [".", "..", "a/b", "a\\b", "C:dir", "../test", " "] {
            assert!(export_name(name).is_err());
        }
        assert_eq!(export_name(" Bayes ").unwrap(), "Bayes");
    }
}

#[cfg(all(test, feature = "diagnostics", target_os = "macos"))]
mod integration;
