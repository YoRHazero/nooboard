use super::{
    domain::{Presentation, State, Summary},
    ports::TrayPort,
};
use crate::localization;
use std::sync::{Arc, Mutex};
struct Displayed {
    summary: Summary,
    language: String,
}
pub struct TrayService {
    port: Arc<dyn TrayPort>,
    displayed: Mutex<Displayed>,
}
impl TrayService {
    pub fn new(port: Arc<dyn TrayPort>, language: String) -> Self {
        Self {
            port,
            displayed: Mutex::new(Displayed {
                summary: Summary::Starting,
                language,
            }),
        }
    }
    pub fn snapshot(&self) -> State {
        self.port.state()
    }
    pub fn update(&self, summary: Summary) {
        let mut displayed = self.displayed.lock().unwrap();
        if displayed.summary != summary {
            displayed.summary = summary;
            self.port
                .render(presentation(&displayed.summary, &displayed.language));
        }
    }
    pub fn refresh(&self, language: &str) {
        let mut displayed = self.displayed.lock().unwrap();
        if displayed.language != language {
            displayed.language = language.into();
            self.port
                .render(presentation(&displayed.summary, &displayed.language));
        }
    }
}
pub fn presentation(summary: &Summary, language: &str) -> Presentation {
    let text = |key| localization::text(language, key);
    let status = match summary {
        Summary::Starting => text("starting"),
        Summary::Failed => text("startFailed"),
        Summary::Running { paused: true, .. } => text("trayPaused"),
        Summary::Running {
            connected,
            transfers,
            ..
        } => text("trayStatus")
            .replace("{{connected}}", &connected.to_string())
            .replace("{{transfers}}", &transfers.to_string()),
    };
    Presentation {
        status,
        open: text("trayOpen"),
        transfers: text("transfers"),
        settings: text("settings"),
        quit: text("menuQuit"),
    }
}
