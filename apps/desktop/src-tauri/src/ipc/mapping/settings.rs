use crate::ipc::contracts::{LocalDevicePatch, SendMode, SyncSettingsPatch};
use nooboard_core::{Mode, Settings};
pub fn sync(mut settings: Settings, patch: SyncSettingsPatch) -> Settings {
    if let Some(v) = patch.discoverable {
        settings.discoverable = v;
    }
    if let Some(v) = patch.mode {
        settings.mode = match v {
            SendMode::Manual => Mode::Manual,
            SendMode::Automatic => Mode::Automatic,
        };
    }
    if let Some(v) = patch.receive {
        settings.receive = v;
    }
    if let Some(v) = patch.paused {
        settings.paused = v;
    }
    if let Some(v) = patch.history {
        settings.history = v;
    }
    if let Some(v) = patch.max_history_entries {
        settings.max_history_entries = v;
    }
    if let Some(v) = patch.history_days {
        settings.history_days = v;
    }
    settings
}
pub fn local(mut settings: Settings, patch: LocalDevicePatch) -> crate::error::Result<Settings> {
    if let Some(v) = patch.device_name {
        settings.device_name = v;
    }
    if let Some(port) = patch.pairing_port {
        let mut address: std::net::SocketAddr = settings
            .pairing_listen_address
            .parse()
            .map_err(|_| crate::error::Error::Core(nooboard_core::Error::Configuration))?;
        address.set_port(port.get());
        settings.pairing_listen_address = address.to_string();
    }
    Ok(settings)
}

use crate::ipc::contracts::*;
pub fn view(settings: nooboard_core::Settings) -> SyncSettings {
    SyncSettings {
        receive_directory: settings
            .receive_directory
            .map(|p| p.to_string_lossy().into_owned()),
        discoverable: settings.discoverable,
        mode: match settings.mode {
            nooboard_core::Mode::Manual => SendMode::Manual,
            nooboard_core::Mode::Automatic => SendMode::Automatic,
        },
        receive: settings.receive,
        paused: settings.paused,
        history: settings.history,
        max_history_entries: settings.max_history_entries,
        history_days: settings.history_days,
    }
}
