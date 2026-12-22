use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use factory_core::{Factory, Metrics, Settings};
use std::{
    fs::{self, File},
    path::PathBuf,
};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

pub const ID: &str = "dev.aifactory.desktop";
pub fn root() -> anyhow::Result<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("AI_FACTORY_DATA_DIR") {
        return Ok(path.into());
    }
    Ok(dirs::data_dir()
        .ok_or_else(|| anyhow::anyhow!("No application data directory"))?
        .join(ID))
}

pub struct Instance {
    _lock: File,
    signal: PathBuf,
}
impl Instance {
    pub fn acquire(root: &std::path::Path) -> anyhow::Result<Option<Self>> {
        fs::create_dir_all(root)?;
        let signal = root.join(".show-window");
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join(".desktop.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self {
                _lock: file,
                signal,
            })),
            Err(std::fs::TryLockError::WouldBlock) => {
                File::options()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(signal)?;
                Ok(None)
            }
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
    pub fn requested(&self) -> bool {
        self.signal.exists() && fs::remove_file(&self.signal).is_ok()
    }
}

fn launcher() -> anyhow::Result<AutoLaunch> {
    let path = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    let path = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .unwrap_or(path);
    let mut builder = AutoLaunchBuilder::new();
    builder
        .set_app_name("AI Factory")
        .set_app_path(
            path.to_str()
                .ok_or_else(|| anyhow::anyhow!("Invalid executable path"))?,
        )
        .set_args(&["--background"]);
    #[cfg(target_os = "macos")]
    builder.set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent);
    Ok(builder.build()?)
}
pub fn load(factory: &Factory) -> anyhow::Result<Settings> {
    let mut settings = factory.settings()?;
    settings.start_at_login = launcher()?.is_enabled()?;
    Ok(settings)
}
pub fn save(factory: &Factory, s: Settings) -> anyhow::Result<Settings> {
    s.validate()?;
    let launcher = launcher()?;
    crate::startup::change_with_persistence(
        launcher.is_enabled()?,
        s.start_at_login,
        |on| {
            (if on {
                launcher.enable()
            } else {
                launcher.disable()
            })
            .map_err(|e| e.to_string())
        },
        || factory.save_settings(s).map_err(|e| format!("{e:#}")),
    )
    .map_err(anyhow::Error::msg)
}

pub struct Tray {
    _icon: TrayIcon,
    running: MenuItem,
    queued: MenuItem,
}
impl Tray {
    pub fn new() -> anyhow::Result<Self> {
        #[cfg(target_os = "linux")]
        gtk::init()?;
        let menu = Menu::new();
        let running = MenuItem::new("Running: —", false, None);
        let queued = MenuItem::new("Queued: —", false, None);
        let show = MenuItem::with_id("show", "Open AI Factory", true, None);
        let quit = MenuItem::with_id("quit", "Quit AI Factory", true, None);
        menu.append_items(&[&running, &queued, &show, &quit])?;
        let image = image::load_from_memory(include_bytes!("../assets/32x32.png"))?.into_rgba8();
        let icon = Icon::from_rgba(image.into_raw(), 32, 32)?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("AI Factory")
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .build()?;
        Ok(Self {
            _icon: tray,
            running,
            queued,
        })
    }
    pub fn update(&self, m: &Metrics) {
        self.running.set_text(format!("Running: {}", m.running));
        self.queued.set_text(format!("Queued: {}", m.queued));
    }
    pub fn action() -> Option<String> {
        #[cfg(target_os = "linux")]
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        MenuEvent::receiver()
            .try_recv()
            .ok()
            .map(|event| event.id.0)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn second_instance_signals_the_first_and_lock_releases() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let first = super::Instance::acquire(&dir).unwrap().unwrap();
        assert!(super::Instance::acquire(&dir).unwrap().is_none());
        assert!(first.requested());
        assert!(!first.requested());
        drop(first);
        assert!(super::Instance::acquire(&dir).unwrap().is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod persistence {
    use super::*;
    #[tokio::test]
    async fn save_and_reopen_desktop_settings_without_a_ui_runtime() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        {
            let engine = Factory::open_with_api(root.clone(), "http://127.0.0.1:1").unwrap();
            let mut draft = serde_json::to_value(engine.settings().unwrap()).unwrap();
            draft["commands"]["codex"] = "fixture-codex".into();
            draft["max_concurrent"] = 7.into();
            let settings: Settings = serde_json::from_value(draft).unwrap();
            settings.validate().unwrap();
            engine.save_settings(settings).unwrap();
            engine.shutdown().await;
        }
        let engine = Factory::open_with_api(root.clone(), "http://127.0.0.1:1").unwrap();
        let saved = engine.settings().unwrap();
        assert_eq!(saved.commands.codex, "fixture-codex");
        assert_eq!(saved.max_concurrent, 7);
        assert_eq!(saved.flows.len(), 4);
        engine.shutdown().await;
        drop(engine);
        std::fs::remove_dir_all(root).unwrap();
    }
}
