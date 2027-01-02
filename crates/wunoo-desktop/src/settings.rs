use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::side::Side;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    /// The one that Wunoo speaks, such as "pt". Empty: that of this computer.
    pub language: String,
    pub download_dir: PathBuf,
    /// Copy on one device, paste on the other.
    pub sync_clipboard: bool,
    pub show_notifications: bool,
    /// Phones that want to know hear what comes in here while nobody is here.
    pub tell_news: bool,
    pub pause_on_call: bool,
    /// Says when the battery of another device runs low.
    pub low_batteries: bool,
    /// Programs here find the microphones of other devices.
    pub microphones: bool,
    /// The camera that is lent if there are several, by its name for PipeWire. Without it, or while
    /// it is not there, it is the one that the desktop would choose.
    pub lent_camera: Option<String>,
    /// While something is dragged, the devices that could take it are at the edge of the screen.
    pub take_drags: bool,
    /// A shortcut opens the field for everything, whatever program is in front.
    pub just_type: bool,
    /// Someone who shows on a phone that it is theirs may go on here without a password.
    pub unlock_by_phone: bool,
    /// Whoever walks away with one of these phones leaves a locked computer behind.
    pub locks_without: BTreeSet<String>,
    /// Whatever sounds on a phone sounds here, as Bluetooth has it. Otherwise it stays there.
    pub phone_speaker: bool,
    /// A device whose screen is seen here is heard here, too, as it was the last time.
    pub hear_screens: bool,
    /// Cards take the colour of the cover, not of where it plays.
    pub cover_colors: bool,
    /// The latest photos of the phones stand on the first page, if there is room.
    pub photos_first: bool,
    /// How large everything in the windows is, in percent.
    pub size: u16,
    /// Paired devices find this computer from wherever they are, through the internet.
    pub from_anywhere: bool,
    /// Somebody was asked whether the Wi-Fi radio should stay awake, and does not mind if it sleeps.
    pub wifi_sleeps: bool,
    /// Your other devices may look through it and take files. Nothing unless chosen.
    pub shared_folder: Option<PathBuf>,
    /// They may also change what is in it.
    pub shared_changes: bool,
    /// What your other devices may start here. Nothing unless chosen.
    pub starts: Vec<Start>,
    /// Devices that lie beside this one: the pointer goes over there.
    pub beside: HashMap<String, Side>,
    /// Devices whose folders are among those of this computer while they are there.
    pub shelves: BTreeSet<String>,
    /// Phones whose new photos are kept on this computer, each in a folder of its own.
    pub keeps_photos: BTreeMap<String, PathBuf>,
}

/// A program of the menu, or a command.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Start {
    /// The name of its entry in the menu. For a command, its own name.
    pub id: String,
    pub name: String,
    pub command: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let name = hostname::get().ok().and_then(|h| h.into_string().ok()).unwrap_or("Computer".into());
        Self {
            name,
            language: String::new(),
            download_dir: dirs::download_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(|| ".".into())
                .join("Wunoo"),
            sync_clipboard: true,
            show_notifications: true,
            tell_news: true,
            pause_on_call: true,
            low_batteries: true,
            microphones: true,
            lent_camera: None,
            take_drags: true,
            just_type: true,
            unlock_by_phone: false,
            locks_without: BTreeSet::new(),
            phone_speaker: false,
            hear_screens: false,
            cover_colors: true,
            photos_first: true,
            size: 100,
            from_anywhere: false,
            wifi_sleeps: false,
            shared_folder: None,
            shared_changes: false,
            starts: vec![],
            beside: HashMap::new(),
            shelves: BTreeSet::new(),
            keeps_photos: BTreeMap::new(),
        }
    }
}

/// `WUNOO_HOME` runs an independent second instance, for development.
pub fn data_dir() -> PathBuf {
    match std::env::var_os("WUNOO_HOME") {
        Some(d) => d.into(),
        // On Windows the other one goes along to other computers, and this belongs to one.
        None => dirs::data_local_dir().unwrap_or_else(|| ".".into()).join("wunoo"),
    }
}

#[cfg(unix)]
pub fn socket_path() -> PathBuf {
    match std::env::var_os("WUNOO_HOME") {
        Some(d) => PathBuf::from(d).join("wunoo.sock"),
        None => dirs::runtime_dir().unwrap_or_else(data_dir).join("wunoo.sock"),
    }
}

/// All pipes of a computer are in one place, so its name says whose it is.
#[cfg(windows)]
pub fn socket_path() -> PathBuf {
    let mut h = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&std::path::absolute(data_dir()).unwrap_or_else(|_| data_dir()), &mut h);
    format!(r"\\.\pipe\wunoo-{:016x}", std::hash::Hasher::finish(&h)).into()
}

pub fn pictures_dir() -> PathBuf {
    match std::env::var_os("WUNOO_HOME") {
        Some(d) => PathBuf::from(d).join("Pictures"),
        None => dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_else(|| ".".into()),
    }
}

/// For files that were copied on another device, see `linux/paste.rs`. Nothing stays there.
pub fn pasted_dir() -> PathBuf {
    match std::env::var_os("WUNOO_HOME") {
        Some(d) => PathBuf::from(d).join("pasted"),
        None => dirs::runtime_dir().unwrap_or_else(data_dir).join("wunoo"),
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Self {
        match std::fs::read(dir.join("settings.json")) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                tracing::warn!("settings are unreadable, using defaults: {e}");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, dir: &Path) {
        let r = serde_json::to_vec_pretty(self)
            .map_err(Into::into)
            .and_then(|b| wunoo_core::identity::write_private(&dir.join("settings.json"), &b));
        if let Err(e) = r {
            tracing::error!("cannot save settings: {e:#}");
        }
    }
}

/// Says everything from now on as it was chosen, or as this computer does.
pub fn speak(chosen: &str) {
    let asked = std::env::var("WUNOO_LANG").ok().filter(|l| !l.is_empty());
    let own = || sys_locale::get_locale().unwrap_or_default();
    let to = wunoo_core::words::speak(&asked.unwrap_or_else(|| if chosen.is_empty() { own() } else { chosen.into() }));
    tracing::debug!("speaks {to}");
}
