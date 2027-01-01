//! Blocking platform work runs on one worker, never in the SDL/UI thread.
//! TV calls originate from this native executable's LS2 connection, not a CLI
//! process trying to impersonate its application identity.
use crate::{
    app_artwork,
    model::{App, Input, Inventory, demo_inventory, valid_app_id},
};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::mpsc, thread};

#[path = "platform-install.rs"]
mod installation;
#[path = "platform-usb.rs"]
mod usb;

pub const APP_ID: &str = "com.monsluma";
pub const HOME_ID: &str = "com.webos.app.home";
pub const FULL_HOME_ID: &str = "com.webos.app.fullhome";

pub fn is_home_id(id: &str) -> bool {
    matches!(id, HOME_ID | FULL_HOME_ID)
}

/// Keep the window surface and SAM lifecycle identity aligned with the executed Home app.
fn home_identity(executable: Option<&std::path::Path>, metadata: Option<&Value>) -> &'static str {
    if let Some(executable) = executable {
        if executable == std::path::Path::new("/usr/bin/com.webos.app.fullhome") {
            return FULL_HOME_ID;
        }
        if executable == std::path::Path::new(LG_HOME_EXE) {
            return HOME_ID;
        }
    }
    if metadata.is_some_and(|value| {
        ["nid", "appId"]
            .iter()
            .any(|key| value.get(key).and_then(Value::as_str) == Some(FULL_HOME_ID))
    }) {
        FULL_HOME_ID
    } else {
        HOME_ID
    }
}

/// Derive the identity from SAM's actual launch, never from a saved preference.
pub fn home_id() -> &'static str {
    let executable = std::env::current_exe().ok();
    let metadata = std::env::args()
        .nth(1)
        .and_then(|arg| serde_json::from_str::<Value>(&arg).ok());
    home_identity(executable.as_deref(), metadata.as_ref())
}
/// LG's Home executable. A root integration may bind-mount Luma over it, so sam starts Luma
/// under LG's own Home manifest and LS2 role (lifecycle v2, keep-alive, no sam restart).
pub const LG_HOME_EXE: &str = "/usr/bin/com.webos.app.home";

/// Whether this process runs in place of LG's Home executable.
pub fn runs_as_lg_home() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe == std::path::Path::new(LG_HOME_EXE)
            || exe == std::path::Path::new("/usr/bin/com.webos.app.fullhome")
    })
}

/// A staged Home records failed raises so SAM can use its restart fallback.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub const HOME_LIFECYCLE_OFF: &str = "/var/lib/luma-home/no-lifecycle";

#[derive(serde::Serialize, serde::Deserialize)]
struct HomeRetry {
    version: String,
    #[serde(default)]
    boot: String,
    #[serde(default)]
    retry_at: u64,
}

const HOME_RETRY_SECONDS: u64 = 5 * 60;

#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub fn home_retry_clock() -> Option<(String, u64)> {
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    let seconds = uptime
        .split_whitespace()
        .next()?
        .split('.')
        .next()?
        .parse()
        .ok()?;
    Some((boot.trim().to_owned(), seconds))
}

/// Reserve one retry at a natural process start. If it crashes or never raises a surface,
/// the reservation keeps subsequent Home presses on the fallback until the next opportunity.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub fn home_lifecycle_allowed(
    path: &std::path::Path,
    version: &str,
    clock: Option<(&str, u64)>,
) -> bool {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => return error.kind() == std::io::ErrorKind::NotFound,
    };
    if !bytes.is_empty() {
        let Ok(marker) = serde_json::from_slice::<HomeRetry>(&bytes) else {
            return false;
        };
        if marker.version.is_empty() || marker.boot.is_empty() && marker.retry_at != 0 {
            return false;
        }
        let due = clock.is_some_and(|(boot, now)| marker.boot != boot || now >= marker.retry_at);
        if marker.version == version && !due {
            return false;
        }
    }
    record_home_fallback(path, version, clock).is_ok()
}

pub fn record_home_fallback(
    path: &std::path::Path,
    version: &str,
    clock: Option<(&str, u64)>,
) -> Result<(), String> {
    let (boot, retry_at) = clock.map_or(("", 0), |(boot, now)| {
        (boot, now.saturating_add(HOME_RETRY_SECONDS))
    });
    let marker = HomeRetry {
        version: version.to_owned(),
        boot: boot.to_owned(),
        retry_at,
    };
    crate::storage::write_atomic(
        path,
        &serde_json::to_vec(&marker).map_err(|e| e.to_string())?,
    )
}

/// Whether a relaunch actually brought a staged Home (webOS 10/11) to the front. Only the
/// compositor's focus or remote input counts: SDL_ShowWindow emits Shown by itself, so Shown
/// and Restored say nothing about whether the raise reached the screen.
#[derive(Debug, Default)]
pub struct ForegroundCheck {
    deadline: Option<std::time::Instant>,
}

impl ForegroundCheck {
    pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

    /// A relaunch arrived. `in_front`: Luma was already focused and visible, so nothing to check.
    pub fn relaunched(&mut self, now: std::time::Instant, in_front: bool) {
        if !in_front {
            self.deadline = Some(now + Self::TIMEOUT);
        }
    }

    /// The compositor focused Luma, or remote input reached it.
    pub fn confirmed(&mut self) -> bool {
        self.deadline.take().is_some()
    }

    /// Whether a pending relaunch has failed by `now`. Reports each failure once.
    pub fn failed(&mut self, now: std::time::Instant) -> bool {
        let failed = self.deadline.is_some_and(|deadline| now >= deadline);
        if failed {
            self.deadline = None;
        }
        failed
    }
}

/// Identity for a direct lifecycle-v2 connection. A staged LG Home keeps its separate
/// root/app-ID registration path; ordinary launches always use Luma's own identity.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub fn direct_lifecycle_id(as_home: bool, replaces_lg_home: bool) -> Option<&'static str> {
    if !as_home {
        Some(APP_ID)
    } else if replaces_lg_home {
        Some(home_id())
    } else {
        None
    }
}

/// What sam asks of a registered app, from one lifecycle reply. Only TV builds register.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    /// Bring the running instance to the front instead of a restart.
    Relaunch,
    /// Exit.
    Close,
}

impl Lifecycle {
    /// Lifecycle v2 (`registerApp`) names the event in `event`; v1 (`registerNativeApp`) in
    /// `message`. Other replies (`registered`, `pause`, keep-alive) need no action.
    #[cfg_attr(
        not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
        allow(dead_code)
    )]
    pub fn from_reply(reply: &Value) -> Option<Self> {
        let name = reply
            .get("event")
            .or_else(|| reply.get("message"))
            .and_then(Value::as_str)?;
        match name {
            "relaunch" => Some(Self::Relaunch),
            "close" => Some(Self::Close),
            _ => None,
        }
    }
}

/// Directory holding assets/, lib/ and splash.png: next to the executable, or the installed
/// package when the executable runs in place of LG's Home.
pub fn install_dir() -> Result<std::path::PathBuf, String> {
    static DIRECTORY: std::sync::OnceLock<Result<std::path::PathBuf, String>> =
        std::sync::OnceLock::new();
    DIRECTORY
        .get_or_init(|| {
            let executable = std::env::current_exe().map_err(|error| error.to_string())?;
            installation::find_directory(&executable, installation::directories())
        })
        .clone()
}

pub fn redirect_to_home() -> Result<bool, String> {
    // The root-only integration mounts this marker with its native Home
    // manifest, or writes it to /var/run on webOS 5/6, where it mounts this
    // executable over LG's (a tile's jail sees /usr/bin without that mount).
    // A normal tile launch then opens that same instance instead of starting
    // a second renderer writing the same preferences.
    let marked = |file| std::fs::read_to_string(file).is_ok_and(|marker| marker.trim() == APP_ID);
    if marked("/usr/palm/applications/com.webos.app.home/.luma-home")
        || marked("/var/run/luma-home")
    {
        thread::spawn(|| {
            call(
                "luna://com.webos.applicationManager/launch",
                json!({"id": std::fs::read_to_string("/var/run/luma-home-target").ok()
                    .filter(|id| is_home_id(id.trim())).map(|id| id.trim().to_owned()).unwrap_or_else(|| HOME_ID.into())}),
            )
        })
        .join()
        .map_err(|_| "Home launch worker failed".to_string())??;
        return Ok(true);
    }
    Ok(false)
}

pub enum Request {
    Refresh,
    RefreshInputs,
    Launch(String),
    ResumeApp(String),
    LaunchWithParams {
        id: String,
        params: serde_json::Value,
    },
    Uninstall(String),
    /// Read (`None`) or change Luma's TV input registration.
    TvInput(Option<bool>),
    /// Read (`None`) or set the TV's Soneca (sleep timer) in minutes; zero is off.
    ScreenOffTimer(Option<u32>),
    /// Hardware Screen Dimmer (0 = restore original picture, 1..=3 = dim below minimum).
    EnergySaving {
        level: u8,
        backup: Option<crate::model::DimmerBackup>,
    },
    /// Read the TV's Energy Saving now, so a level changed in LG's own menu is shown.
    ReadEnergySaving,
    ReapplyDimmer(u8),
    Recent {
        generation: u64,
        command: crate::recents::Command,
    },
    IptvStore,
}
pub enum Response {
    Inventory(Result<(Inventory, Option<String>), String>),
    Inputs(Result<Vec<Input>, String>),
    Launched {
        id: String,
        result: Result<(), String>,
    },
    Uninstalled {
        id: String,
        result: Result<(), String>,
    },
    ScreenOffTimer {
        request: Option<u32>,
        result: Result<u32, String>,
    },
    TvInput {
        request: Option<bool>,
        result: Result<bool, String>,
    },
    EnergySaving {
        level: u8,
        result: Result<Option<crate::model::DimmerBackup>, String>,
    },
    EnergySavingRead(Result<bool, String>),
    Recent {
        generation: u64,
        command: crate::recents::Command,
        result: Result<Option<Vec<crate::recents::Entry>>, String>,
    },
    IptvStore(Result<crate::iptv_store::IptvStore, String>),
}

enum CatalogRequest {
    Refresh,
    Inputs,
    IptvStore,
    Uninstall(String),
}

pub struct Platform {
    sender: mpsc::Sender<Request>,
    catalog: mpsc::Sender<CatalogRequest>,
    pub receiver: mpsc::Receiver<Response>,
    pub webos: bool,
    input_changed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    dimmer_woke: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Platform {
    pub fn new(webos: bool) -> Self {
        let (sender, requests) = mpsc::channel();
        let (responses, receiver) = mpsc::channel();
        let input_changed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
        if webos {
            let changed = input_changed.clone();
            // Subscribe from the native process, off the SDL and inventory threads.
            // Coalesce bursts rather than queueing one inventory request per event.
            thread::spawn(move || {
                // Prevent LG's 15-min "No Signal Auto Power Off" from shutting down the TV
                // while resting on MonsLuma Home with an idle HDMI input underneath.
                let _ = call(
                    "luna://com.webos.settingsservice/setSystemSettings",
                    json!({"category":"time", "settings":{"noSignalAutoOff":"off"}}),
                );
                if let Err(error) = crate::luna::subscribe(
                    None,
                    "luna://com.webos.service.eim/getAllInputStatus",
                    &json!({"subscribe": true}),
                    std::time::Duration::from_secs(4),
                    move |reply| {
                        if reply.get("returnValue").and_then(Value::as_bool) == Some(true)
                            && reply.get("devices").is_some_and(Value::is_array)
                        {
                            changed.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    },
                ) {
                    eprintln!("Luma input subscription: {error}; using periodic refresh");
                }
            });
        }
        let (catalog, catalog_requests) = mpsc::channel();
        let catalog_responses = responses.clone();
        thread::spawn(move || {
            let desktop_inventory = demo_inventory();
            let mut storage = usb::Storage::default();
            while let Ok(request) = catalog_requests.recv() {
                let response = match request {
                    CatalogRequest::Refresh => Response::Inventory(if webos {
                        inventory(&mut storage)
                    } else {
                        Ok((desktop_inventory.clone(), None))
                    }),
                    CatalogRequest::Inputs => Response::Inputs(if webos {
                        input_inventory(&mut storage)
                    } else {
                        Ok(desktop_inventory.inputs.clone())
                    }),
                    CatalogRequest::Uninstall(id) => {
                        let result = uninstall_request(&id).and_then(|_| uninstall_native(&id));
                        Response::Uninstalled { id, result }
                    }
                    CatalogRequest::IptvStore => Response::IptvStore(if webos {
                        crate::iptv_store::read_installed(
                            std::path::Path::new(crate::iptv_store::NATIVE_APP),
                            std::path::Path::new(crate::iptv_store::NATIVE_DATA),
                            std::path::Path::new(crate::iptv_store::LOCAL_STORAGE),
                        )
                    } else {
                        Ok(crate::iptv_store::IptvStore::default())
                    }),
                };
                if catalog_responses.send(response).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut desktop_inventory = demo_inventory();
            let mut desktop_tv_input = false;
            let mut desktop_screen_off: u32 = 0;
            let mut desktop_energy_mode = "off".to_owned();
            let mut desktop_recents = if webos {
                vec![]
            } else {
                crate::recents::demo()
            };
            while let Ok(request) = requests.recv() {
                let response = match request {
                    Request::Recent {
                        generation,
                        command,
                    } => {
                        let result = if webos {
                            recent_call(&command).and_then(|reply| {
                                if command == crate::recents::Command::List {
                                    crate::recents::normalize(&reply).map(Some)
                                } else {
                                    Ok(None)
                                }
                            })
                        } else {
                            // Isolated in-memory history; desktop actions never call a TV.
                            match &command {
                                crate::recents::Command::List => Ok(Some(desktop_recents.clone())),
                                crate::recents::Command::Close(id) => {
                                    desktop_recents.retain(|entry| &entry.app.id != id);
                                    Ok(None)
                                }
                                crate::recents::Command::Launch(_) => Ok(None),
                            }
                        };
                        Response::Recent {
                            generation,
                            command,
                            result,
                        }
                    }
                    Request::IptvStore => {
                        Response::IptvStore(Ok(crate::iptv_store::IptvStore::default()))
                    }
                    Request::Refresh => Response::Inventory(Ok((desktop_inventory.clone(), None))),
                    Request::RefreshInputs => {
                        Response::Inputs(Ok(desktop_inventory.inputs.clone()))
                    }
                    Request::Uninstall(id) => {
                        let result = uninstall_request(&id).map(|_| {
                            desktop_inventory.apps.retain(|app| app.id != id);
                            desktop_recents.retain(|entry| entry.app.id != id);
                        });
                        Response::Uninstalled { id, result }
                    }
                    Request::Launch(id) => {
                        let result = if webos {
                            if crate::scroll_preview::is_placeholder(&id) {
                                Err("Scroll preview cards cannot be launched".into())
                            } else if id.starts_with("luma.usb.") {
                                usb::launch(&id)
                            } else if !valid_app_id(&id) {
                                Err("Invalid application identifier".into())
                            } else {
                                call(
                                    "luna://com.webos.applicationManager/launch",
                                    json!({"id": id}),
                                )
                                .map(|_| ())
                            }
                        } else {
                            Ok(())
                        };
                        Response::Launched { id, result }
                    }
                    Request::ResumeApp(id) => {
                        let result = if webos {
                            recent_call(&crate::recents::Command::Launch(id.clone())).map(|_| ())
                        } else {
                            Ok(())
                        };
                        Response::Launched { id, result }
                    }
                    Request::LaunchWithParams { id, params } => {
                        let result = if webos {
                            if !valid_app_id(&id) {
                                Err("Invalid application identifier".into())
                            } else {
                                call(
                                    "luna://com.webos.applicationManager/launch",
                                    json!({"id": id, "params": params}),
                                )
                                .map(|_| ())
                            }
                        } else {
                            Ok(())
                        };
                        Response::Launched { id, result }
                    }
                    Request::ScreenOffTimer(request) => Response::ScreenOffTimer {
                        request,
                        result: if webos {
                            screen_off_timer(request)
                        } else {
                            // Desktop previews keep the delay in memory, never a TV's.
                            if let Some(minutes) = request {
                                desktop_screen_off = minutes;
                            }
                            Ok(desktop_screen_off)
                        },
                    },
                    Request::TvInput(request) => Response::TvInput {
                        request,
                        result: if webos {
                            tv_input(request)
                        } else {
                            // Desktop previews keep the registration in memory, never a TV's.
                            if let Some(enable) = request {
                                desktop_tv_input = enable;
                            }
                            Ok(desktop_tv_input)
                        },
                    },
                    Request::EnergySaving { level, backup } => {
                        let result = if webos {
                            set_dimmer(level, backup)
                        } else if level > 0 {
                            desktop_energy_mode = "max".into();
                            Ok(Some(backup.unwrap_or_else(|| crate::model::DimmerBackup {
                                energy_saving: "off".into(),
                                backlight: Some(70),
                                oled_light: None,
                                contrast: Some(85),
                                brightness: Some(50),
                                dimension: None,
                                pwm_duty: Some(170),
                            })))
                        } else {
                            desktop_energy_mode = "off".into();
                            Ok(None)
                        };
                        Response::EnergySaving { level, result }
                    }
                    Request::ReapplyDimmer(level) => {
                        if webos && let Err(error) = reapply_dimmer(level) {
                            eprintln!("Luma dimmer resume: {error}");
                        }
                        continue;
                    }
                    Request::ReadEnergySaving => Response::EnergySavingRead(if webos {
                        read_energy_saving()
                    } else {
                        Ok(desktop_energy_mode != "off")
                    }),
                };
                if responses.send(response).is_err() {
                    break;
                }
            }
        });
        Self {
            sender,
            catalog,
            receiver,
            webos,
            input_changed,
            dimmer_woke: Default::default(),
        }
    }

    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    pub fn watch_dimmer_power(&self) {
        let woke = self.dimmer_woke.clone();
        thread::spawn(move || {
            let mut active = false;
            if let Err(error) = crate::luna::subscribe(
                None,
                "luna://com.webos.service.tvpower/power/getPowerState",
                &json!({"subscribe": true}),
                std::time::Duration::from_secs(4),
                move |reply| {
                    if let Some(state) = reply["state"].as_str() {
                        let next = state.eq_ignore_ascii_case("active");
                        if next && !active {
                            woke.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        active = next;
                    }
                },
            ) {
                eprintln!("Luma dimmer power: {error}; using Home focus");
            }
        });
    }

    pub fn take_dimmer_wake(&self) -> bool {
        self.dimmer_woke
            .swap(false, std::sync::atomic::Ordering::Relaxed)
    }

    pub fn send(&self, request: Request) {
        if !self.webos {
            let _ = self.sender.send(request);
            return;
        }
        let request = match request {
            Request::Refresh => CatalogRequest::Refresh,
            Request::RefreshInputs => CatalogRequest::Inputs,
            Request::IptvStore => CatalogRequest::IptvStore,
            Request::Uninstall(id) => CatalogRequest::Uninstall(id),
            other => {
                let _ = self.sender.send(other);
                return;
            }
        };
        let _ = self.catalog.send(request);
    }

    pub fn take_input_changed(&self) -> bool {
        self.input_changed
            .swap(false, std::sync::atomic::Ordering::Relaxed)
    }
}

fn uninstall_native(id: &str) -> Result<(), String> {
    let command = helper_command("uninstall-app", &[id.to_owned()])?;
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let result = crate::luna::call_with_timeout(
        "luna://org.webosbrew.hbchannel.service/exec",
        &json!({"command": command}),
        std::time::Duration::from_secs(20),
    );
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let result = raw_call(
        "luna://org.webosbrew.hbchannel.service/exec",
        &json!({"command": command}),
    );
    let result = result
        .and_then(checked_response)
        .and_then(|envelope| command_reply(&envelope))
        .map(|_| ());
    if let Err(error) = result {
        // A lost completion reply does not imply the mutation
        // failed. Reconcile against complete inventory reads,
        // never by issuing the uninstall a second time.
        let mut confirmed = false;
        for attempt in 0..3 {
            if attempt > 0 {
                thread::sleep(std::time::Duration::from_millis(500));
            }
            let check = inventory_read("luna://com.webos.applicationManager/listApps", "apps")
                .and_then(|apps| inventory_confirms_removal(&apps, id));
            match check {
                Ok(true) => {
                    confirmed = true;
                    break;
                }
                Ok(false) => {}
                Err(read_error) => {
                    eprintln!("Luma uninstall inventory: {read_error}");
                    break;
                }
            }
        }
        if confirmed { Ok(()) } else { Err(error) }
    } else {
        Ok(())
    }
}

/// Homebrew remains the privilege boundary for normal app jails. Each argument is shell-quoted
/// independently; there is no interpreter source and no untrusted command name.
fn helper_command(operation: &str, arguments: &[String]) -> Result<String, String> {
    let executable = install_dir()?.join("luma-helper");
    let quote = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
    let mut parts = vec![quote(&executable.to_string_lossy()), quote(operation)];
    parts.extend(arguments.iter().map(|argument| quote(argument)));
    Ok(parts.join(" "))
}

/// Quote for the exec service's shell and systemd's ExecStart environment expansion. Shell
/// quoting alone does not protect `$` variables inside the embedded installer script.
/// Doubling dollars works on older TV systemd versions without --expand-environment=no.
/// Leave `%` untouched: systemd-run passes ExecStart over D-Bus, not through unit-file parsing.
fn update_argument(value: &str) -> String {
    let escaped = value.replace('$', "$$");
    format!("'{}'", escaped.replace('\'', "'\\''"))
}

/// Hands a downloaded, verified update to `tv/self-update.sh`, run as root through Homebrew
/// Channel's exec in its own systemd unit: exec ends its children when the call returns, and the
/// install closes Luma.
pub fn start_update(
    release: &crate::update::Release,
    attempt: &str,
    ipk: &std::path::Path,
) -> Result<(), String> {
    let directory = install_dir()?;
    let command = format!(
        "systemd-run --unit=luma-update-{} --collect /bin/sh -c {} self-update {} {} {} {} {}",
        attempt,
        update_argument(include_str!("../tv/self-update.sh")),
        update_argument(&ipk.to_string_lossy()),
        update_argument(&release.sha256),
        update_argument(&release.version),
        update_argument(&directory.to_string_lossy()),
        update_argument(attempt),
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    // systemd-run prints nothing on stdout once the unit started; only its exit status counts.
    // A transport error can be ambiguous: the worker preserves the IPK and observes the result.
    for key in ["returnCode", "exitCode"] {
        if let Some(code) = envelope.get(key)
            && code != 0
            && code != "0"
        {
            let stderr = envelope.get("stderrString").and_then(Value::as_str);
            return Err(format!(
                "The installer could not be started ({key}={code}): {}",
                output_excerpt(stderr.unwrap_or(""))
            ));
        }
    }
    Ok(())
}

/// Installs a companion app IPK (such as LGIPTV) without closing Luma.
pub fn install_package(id: &str, ipk: &std::path::Path) -> Result<(), String> {
    if !valid_app_id(id) {
        return Err("Invalid package identifier".into());
    }
    let ipk_str = ipk.to_string_lossy();
    let script = format!(
        "OUT=$(mktemp /tmp/luma-inst.XXXXXX); \
         luna-send -i -w 180000 luna://com.webos.appInstallService/dev/install '{{\"id\":\"{id}\",\"ipkUrl\":\"{ipk_str}\",\"subscribe\":true}}' >\"$OUT\" 2>&1 </dev/null & \
         PID=$!; i=0; \
         while [ $i -lt 180 ]; do \
           grep -q '\"state\": *\"installed\"' \"$OUT\" && break; \
           grep -q -E '\"returnValue\": *false|\"state\": *\"[^\"]*(fail|error|cancel)' \"$OUT\" && break; \
           kill -0 \"$PID\" 2>/dev/null || break; \
           i=$((i + 1)); sleep 1; \
         done; \
         kill \"$PID\" 2>/dev/null || true; wait \"$PID\" 2>/dev/null || true; \
         OK=0; grep -q '\"state\": *\"installed\"' \"$OUT\" && OK=1; \
         head -c 600 \"$OUT\"; rm -f \"$OUT\"; [ $OK = 1 ]"
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": script}),
    )?;
    for key in ["returnCode", "exitCode"] {
        if let Some(code) = envelope.get(key)
            && code != 0
            && code != "0"
        {
            let stderr = envelope
                .get("stderrString")
                .or_else(|| envelope.get("stdoutString"))
                .and_then(Value::as_str);
            return Err(format!(
                "Package installation failed ({key}={code}): {}",
                output_excerpt(stderr.unwrap_or(""))
            ));
        }
    }
    Ok(())
}

/// Read only the root-owned result; the caller matches its unguessable attempt ID.
pub fn update_result_for(
    attempt: Option<&str>,
) -> Result<Option<crate::update::InstallResult>, String> {
    let file = match attempt {
        Some(id) if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
            format!("result.{id}.json")
        }
        Some(_) => return Err("Invalid update attempt".into()),
        None => "result.json".into(),
    };
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({
            "command": format!("cat /var/lib/luma-update/{file} 2>/dev/null || true")
        }),
    )?;
    let output = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if output.is_empty() {
        return Ok(None);
    }
    serde_json::from_str(output)
        .map(Some)
        .map_err(|e| format!("Invalid installer result: {e}"))
}

/// Reads or changes whether LG lists Luma as a TV input, through the packaged native helper
/// (`luma-helper tv-input`). It verifies LG's input list itself and rolls back an unlisted add.
fn tv_input(request: Option<bool>) -> Result<bool, String> {
    let command = helper_command(
        "tv-input",
        &[match request {
            None => "status",
            Some(true) => "enable",
            Some(false) => "disable",
        }
        .to_owned()],
    )?;
    let payload = json!({"command": command});
    // Up to three EIM calls of at most 4 s each: longer than the default Luna timeout.
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let envelope = crate::luna::call_with_timeout(
        "luna://org.webosbrew.hbchannel.service/exec",
        &payload,
        std::time::Duration::from_secs(20),
    );
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let envelope = raw_call("luna://org.webosbrew.hbchannel.service/exec", &payload);
    inventory_payload(&envelope.and_then(checked_response)?, "registered")?
        .as_bool()
        .ok_or_else(|| "Invalid TV input status".into())
}

fn parse_i64_setting(val: Option<&Value>) -> Option<i64> {
    match val {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn read_pwm_duty() -> Option<i64> {
    if let Ok(s) = std::fs::read_to_string("/sys/class/rtk-pwm/pwm-M-0/duty")
        && let Ok(v) = s.trim().parse::<i64>()
    {
        return Some(v);
    }
    let env = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": "cat /sys/class/rtk-pwm/pwm-M-0/duty 2>/dev/null || true"}),
    )
    .ok()?;
    env.get("stdoutString")
        .and_then(Value::as_str)
        .and_then(|s| s.trim().parse::<i64>().ok())
}

fn write_pwm_duty(duty: i64, delay_ms: u64) -> Result<(), String> {
    // Safety clamp: never allow 0 (pitch black) or > 255.
    let safe = duty.clamp(2, 255);
    let sleep_cmd = if delay_ms > 0 {
        format!("usleep {}; ", delay_ms * 1000)
    } else {
        String::new()
    };
    let cmd = format!(
        "{sleep_cmd}for d in /sys/class/rtk-pwm/pwm-M-0 /sys/class/rtk-pwm/pwm-M-1; do [ -w \"$d/duty\" ] && echo {safe} > \"$d/duty\" && [ -w \"$d/apply\" ] && echo 1 > \"$d/apply\"; done"
    );
    call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": cmd}),
    )?;
    Ok(())
}

fn read_picture_backup() -> crate::model::DimmerBackup {
    let mut b = crate::model::DimmerBackup {
        energy_saving: "off".into(),
        backlight: Some(70),
        oled_light: None,
        contrast: Some(85),
        brightness: Some(50),
        dimension: None,
        pwm_duty: read_pwm_duty(),
    };
    if let Ok(current) = call(
        "luna://com.webos.settingsservice/getSystemSettings",
        json!({"category":"picture", "keys":["energySaving","backlight","contrast","brightness"]}),
    ) {
        if let Some(dim) = current.get("dimension")
            && dim.is_object()
        {
            b.dimension = Some(dim.clone());
        }
        if let Some(s) = current.get("settings") {
            if let Some(es) = s.get("energySaving").and_then(Value::as_str)
                && !es.is_empty()
                && es != "screen_off"
            {
                b.energy_saving = es.to_owned();
            }
            if let Some(bl) = parse_i64_setting(s.get("backlight")) {
                b.backlight = Some(bl);
            }
            if let Some(ct) = parse_i64_setting(s.get("contrast")) {
                b.contrast = Some(ct);
            }
            if let Some(br) = parse_i64_setting(s.get("brightness")) {
                b.brightness = Some(br);
            }
        }
    }
    b
}

/// Hardware LED Backlight Screen Dimmer via LG's Realtek PWM sysfs (`/sys/class/rtk-pwm/pwm-M-*/duty`)
/// + `energySaving`. Works globally across ALL apps, UI, video planes, DRM and HDMI with 0% CPU.
/// LG's `energySaving: "max"` stops at duty=13/255; levels 2 & 3 push the physical LED PWM down to
/// duty=6 (half of LG's minimum) and duty=2 (ultra-dark, safe floor >= 2).
fn set_dimmer(
    level: u8,
    existing_backup: Option<crate::model::DimmerBackup>,
) -> Result<Option<crate::model::DimmerBackup>, String> {
    if level == 0 {
        let b = existing_backup.unwrap_or_else(|| crate::model::DimmerBackup {
            energy_saving: "off".into(),
            backlight: Some(70),
            oled_light: None,
            contrast: Some(85),
            brightness: Some(50),
            dimension: None,
            pwm_duty: Some(170),
        });
        let es = if b.energy_saving.is_empty()
            || b.energy_saving == "max"
            || b.energy_saving == "screen_off"
        {
            "off"
        } else {
            b.energy_saving.as_str()
        };
        let _ = call(
            "luna://com.webos.settingsservice/setSystemSettings",
            json!({"category":"picture", "settings":{"energySaving": es}}),
        );
        // Ensure physical PWM duty returns to the saved normal level (never stuck below 13).
        let restore_duty = b.pwm_duty.filter(|&d| d >= 13).unwrap_or(170);
        let _ = write_pwm_duty(restore_duty, 150);
        return Ok(None);
    }

    let backup = existing_backup.unwrap_or_else(read_picture_backup);
    // First put LG's energySaving at "max" (sets pqcontroller floor to duty=13 so it won't fight us),
    // then override the physical LED PWM duty directly after 180ms.
    let _ = call(
        "luna://com.webos.settingsservice/setSystemSettings",
        json!({"category":"picture", "settings":{"energySaving":"max"}}),
    );
    write_pwm_duty(dimmer_duty(level).ok_or("Invalid dimmer level")?, 180)?;
    Ok(Some(backup))
}

fn dimmer_duty(level: u8) -> Option<i64> {
    match level {
        1 => Some(13), // LG's native minimum
        2 => Some(6),
        3 => Some(2), // Safe physical floor
        _ => None,
    }
}

fn reapply_dimmer(level: u8) -> Result<(), String> {
    let Some(target) = dimmer_duty(level) else {
        return Ok(());
    };
    let mut changed = false;
    for channel in ["pwm-M-0", "pwm-M-1"] {
        let directory = std::path::Path::new("/sys/class/rtk-pwm").join(channel);
        let duty = directory.join("duty");
        let value = match std::fs::read_to_string(&duty) {
            Ok(value) => value,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{channel}: {error}")),
        };
        if value.trim().parse::<i64>().ok() == Some(target) {
            continue;
        }
        std::fs::write(duty, format!("{target}\n"))
            .and_then(|()| std::fs::write(directory.join("apply"), b"1\n"))
            .map_err(|error| format!("{channel}: {error}"))?;
        changed = true;
    }
    if changed {
        eprintln!("Luma dimmer resume: restored level {level} (PWM {target})");
    }
    Ok(())
}

/// Whether the TV's Energy Saving is on for the picture mode now shown. Any level but Off counts as
/// on, so a level chosen in LG's menu (Minimum, Medium, Automatic...) shows as on as well.
fn read_energy_saving() -> Result<bool, String> {
    let current = call(
        "luna://com.webos.settingsservice/getSystemSettings",
        json!({"category":"picture", "keys":["energySaving"]}),
    )?;
    current
        .get("settings")
        .and_then(|settings| settings.get("energySaving"))
        .and_then(Value::as_str)
        .map(|value| value != "off")
        .ok_or_else(|| "The TV did not return its Energy Saving".to_owned())
}

/// Read or change the TV's native Soneca (Sleep Timer) via LG's `tvReservationAgent/timer/sleep`
/// (with `settingsservice` mirrored as fallback). Zero turns the TV's sleep timer off.
fn screen_off_timer(minutes: Option<u32>) -> Result<u32, String> {
    fn parse_u32_field(val: Option<&Value>) -> u32 {
        match val {
            Some(Value::Number(n)) => n.as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or(0),
            Some(Value::String(s)) => s.trim().parse::<u32>().unwrap_or(0),
            _ => 0,
        }
    }

    match minutes {
        Some(minutes) => {
            let min_str = minutes.to_string();
            let native = call(
                "luna://com.webos.service.tvReservationAgent/timer/sleep/add",
                json!({"sleepTimeMinute": min_str}),
            );
            let value = if minutes == 0 {
                "off".to_owned()
            } else {
                min_str
            };
            let legacy = call(
                "luna://com.webos.settingsservice/setSystemSettings",
                json!({"category":"time", "settings":{"sleepTimer": value}}),
            );
            if native.is_ok() || legacy.is_ok() {
                Ok(minutes)
            } else {
                Err(native
                    .err()
                    .or_else(|| legacy.err())
                    .unwrap_or_else(|| "Failed to update sleep timer".to_owned()))
            }
        }
        None => {
            if let Ok(current) = call(
                "luna://com.webos.service.tvReservationAgent/timer/sleep/getRemainTime",
                json!({}),
            ) {
                let mins = parse_u32_field(current.get("sleepTimeMinute"));
                let secs = parse_u32_field(current.get("sleepTimeSecond"));
                let total = if mins > 0 || secs > 0 {
                    mins.saturating_add(u32::from(secs > 0)).max(1)
                } else {
                    0
                };
                return Ok(total);
            }
            let current = call(
                "luna://com.webos.settingsservice/getSystemSettings",
                json!({"category":"time", "keys":["sleepTimer"]}),
            )?;
            match current
                .get("settings")
                .and_then(|settings| settings.get("sleepTimer"))
                .and_then(Value::as_str)
            {
                Some("off") => Ok(0),
                Some(text) => text
                    .parse::<u32>()
                    .map_err(|_| "The TV returned an unknown Soneca value".to_owned()),
                None => Err("The TV did not return its Soneca".to_owned()),
            }
        }
    }
}

/// The input key of the TV's remote, 249, pressed and let go as the kernel's own reader sees it:
/// the TV opens its list of inputs.
fn input_key() -> Vec<u8> {
    let event = |kind: u16, code: u16, value: i32| {
        // The time comes first; the kernel fills it in.
        let mut e = vec![0; 2 * size_of::<usize>()];
        e.extend(kind.to_ne_bytes());
        e.extend(code.to_ne_bytes());
        e.extend(value.to_ne_bytes());
        e
    };
    [
        event(1, 249, 1),
        event(0, 0, 0),
        event(1, 249, 0),
        event(0, 0, 0),
    ]
    .concat()
}
/// Opens the list of inputs over the home screen.
pub fn open_inputs() {
    let press = || {
        let remote = (0..32).find(|n| {
            let name = format!("/sys/class/input/event{n}/device/name");
            std::fs::read_to_string(name).is_ok_and(|n| n.trim() == "LGE RCU")
        })?;
        let device = format!("/dev/input/event{remote}");
        let mut device = std::fs::OpenOptions::new().write(true).open(device).ok()?;
        std::io::Write::write_all(&mut device, &input_key()).ok()
    };
    if press().is_none() {
        // Without the right to press keys the list has to be asked for.
        std::thread::spawn(|| {
            let list = json!({"appId": "com.webos.app.quickinputpicker"});
            if let Err(error) = call("com.webos.service.systemUIManager/launch", list) {
                eprintln!("Input list: {error}")
            }
        });
    }
}

/// Protect launcher identities and vendor system namespaces, never titles.
/// Conservatively includes removable vendor apps until firmware provides a
/// reliable cross-version removability flag.
pub fn can_uninstall(id: &str) -> bool {
    valid_app_id(id)
        && !id.starts_with(crate::model::CUSTOM_TILE_PREFIX)
        && !crate::scroll_preview::is_placeholder(id)
        && !["com.webos.", "com.palm.", "com.lge."]
            .iter()
            .any(|prefix| id.starts_with(prefix))
        && !matches!(
            id,
            APP_ID
                | HOME_ID
                | "com.luma.native"
                | "com.luma.launcher"
                | "com.luma.launcher.native"
                | "org.webosbrew.hbchannel"
                | "org.webosbrew.hbchannel.service"
                | "org.webosbrew.homechooser"
        )
}

pub fn uninstall_request(id: &str) -> Result<(&'static str, Value), String> {
    if !can_uninstall(id) {
        return Err("This application is protected from deletion".into());
    }
    // The elevated helper subscribes to normal remove and waits for status 31.
    // Homebrew's uninstall uses dev/remove, which rejects Content Store apps.
    // Send once: an ambiguous timeout must never automatically retry a mutation.
    Ok((
        "luna://com.webos.appInstallService/remove",
        json!({"id": id, "subscribe": true}),
    ))
}

/// Use the unfiltered inventory: a hidden/system app must not look uninstalled
/// merely because it would be excluded from Luma's visible catalogue.
pub fn inventory_confirms_removal(apps: &Value, id: &str) -> Result<bool, String> {
    let apps = apps
        .as_array()
        .filter(|apps| apps.len() <= 1000)
        .ok_or("Invalid app inventory while confirming deletion")?;
    let mut present = false;
    for app in apps {
        let app_id = app
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| valid_app_id(id))
            .ok_or("Incomplete app inventory while confirming deletion")?;
        present |= app_id == id;
    }
    Ok(!present)
}

fn raw_call(uri: &str, payload: &Value) -> Result<Value, String> {
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let response = crate::luna::call(uri, payload);
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let response: Result<Value, String> = {
        let _ = (uri, payload);
        Err("Native Luna services are only available in an ARM webOS build".into())
    };
    response
}

/// The end of the error `luna::call` gives when no reply arrives.
const TIMED_OUT: &str = "The TV service timed out";

fn call(uri: &str, payload: Value) -> Result<Value, String> {
    raw_call(uri, &payload)
        .and_then(checked_response)
        .map_err(|error| {
            let error = format!("{uri}: {error}");
            eprintln!("Luma TV service: {error}");
            error
        })
}

fn checked_response(value: Value) -> Result<Value, String> {
    if value.get("returnValue").and_then(Value::as_bool) != Some(true) {
        return Err(value
            .get("errorText")
            .and_then(Value::as_str)
            .unwrap_or("The TV denied this action")
            .chars()
            .take(240)
            .collect());
    }
    Ok(value)
}

fn inventory_read(uri: &str, field: &str) -> Result<Value, String> {
    inventory_read_with_payload(uri, field, json!({}))
}

fn inventory_read_with_payload(uri: &str, field: &str, payload: Value) -> Result<Value, String> {
    // In place of LG's Home, Luma holds LG Home's LS2 role and asks sam/EIM itself: an early
    // root integration can bring this Home up long before Homebrew's service starts (~21 s vs
    // ~51 s into a cold boot). A refused call answers at once and falls back below.
    if runs_as_lg_home()
        && let Ok(response) = call(uri, payload.clone())
        && let Some(value) = response.get(field)
    {
        return Ok(value.clone());
    }
    // Fixed inventory commands use Homebrew's elevated service.
    // Use the same one-reply invocation as the web launcher, without guessing
    // CLI behavior from a firmware-version string.
    let payload = payload.to_string().replace('\'', "'\\''");
    let command = format!(
        "if [ \"$(id -u)\" = 0 ]; then /usr/bin/luna-send -n 1 -w 4000 {uri} '{payload}'; else printf '%s\\n' '{{\"returnValue\":false,\"errorText\":\"Homebrew Channel needs root access\"}}'; fi"
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    inventory_payload(&envelope, field).map_err(|error| {
        let error = format!("{uri}: {error}");
        eprintln!("Luma TV inventory: {error}");
        error
    })
}

pub fn read_app_icons(source: &app_artwork::Source) -> Result<Vec<Vec<u8>>, String> {
    if !cfg!(feature = "webos") {
        return Err("Installed artwork is only read on TV builds".into());
    }
    let command = helper_command(
        "read-app-icon",
        &[serde_json::to_string(source).map_err(|e| e.to_string())?],
    )?;
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    let icons = inventory_payload(&envelope, "icons")?;
    let mut remaining = app_artwork::MAX_FILE;
    icons
        .as_array()
        .ok_or("Invalid installed icon reply")?
        .iter()
        .map(|value| {
            let hex = value.as_str().ok_or("Invalid installed icon data")?;
            if hex.len() % 2 != 0 || hex.len() / 2 > remaining {
                return Err("Installed icon reply exceeds its size limit".into());
            }
            remaining -= hex.len() / 2;
            hex.as_bytes()
                .chunks_exact(2)
                .map(|pair| {
                    let digit = |b: u8| {
                        (b as char)
                            .to_digit(16)
                            .ok_or("Invalid installed icon encoding")
                    };
                    Ok((digit(pair[0])? * 16 + digit(pair[1])?) as u8)
                })
                .collect()
        })
        .collect()
}

fn output_excerpt(output: &str) -> String {
    output
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .take(320)
        .collect()
}

fn inventory_payload(envelope: &Value, field: &str) -> Result<Value, String> {
    let response = command_reply(envelope)?;
    response
        .get(field)
        .cloned()
        .ok_or_else(|| format!("Missing TV inventory field: {field}"))
}

fn command_reply(envelope: &Value) -> Result<Value, String> {
    let stdout = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or("");
    let stderr = envelope
        .get("stderrString")
        .and_then(Value::as_str)
        .unwrap_or("");
    let failure = |reason: &str| {
        format!(
            "{reason}; stdout: {}; stderr: {}",
            output_excerpt(stdout),
            output_excerpt(stderr),
        )
    };
    for key in ["returnCode", "exitCode"] {
        if let Some(code) = envelope.get(key)
            && code != 0
            && code != "0"
        {
            return Err(failure(&format!(
                "Homebrew inventory command failed ({key}={code})"
            )));
        }
    }
    if stdout.trim().is_empty() {
        return Err(failure("Homebrew returned no inventory"));
    }
    if stdout.len() > 2 * 1024 * 1024 {
        return Err("Homebrew inventory exceeds the 2 MiB limit".into());
    }
    // Parse an entire JSON object, including pretty-printed multi-line replies.
    // A stream parser permits CLI timing text after that object; a preamble can
    // precede its opening brace. Never mistake a nested one-line app for a reply.
    let start = stdout
        .find('{')
        .ok_or_else(|| failure("Homebrew inventory contains no JSON object"))?;
    let response = serde_json::Deserializer::from_str(&stdout[start..])
        .into_iter::<Value>()
        .next()
        .ok_or_else(|| failure("Homebrew inventory contains no JSON reply"))?
        .map_err(|error| {
            failure(&format!(
                "Homebrew inventory JSON could not be parsed: {error}"
            ))
        })?;
    if !response.is_object() || !response.get("returnValue").is_some_and(Value::is_boolean) {
        return Err(failure("Homebrew inventory JSON is not a Luna response"));
    }
    checked_response(response)
}

/// A refusal is safe to repeat through Homebrew; after a timeout the TV may still be acting on the
/// request, so it is not sent twice.
fn needs_elevated_retry(direct: &Result<Value, String>) -> bool {
    matches!(direct, Err(error) if !error.ends_with(TIMED_OUT))
}

fn recent_call(command: &crate::recents::Command) -> Result<Value, String> {
    let (uri, payload) = command.request()?;
    // Homebrew's service exits when idle and takes ~4 s to start again, which delayed every app
    // opened after a pause. In place of LG's Home, Luma asks the TV itself, as the inventory does.
    // Close keeps the elevated route.
    if runs_as_lg_home() && !matches!(command, crate::recents::Command::Close(_)) {
        let direct = call(uri, payload.clone());
        if !needs_elevated_retry(&direct) {
            return direct;
        }
    }
    // The native process uses its own authenticated Homebrew connection, as
    // inventory does. Fixed operations only; no app-ID impersonation or retries
    // of mutations after an ambiguous timeout. LG owns close/keep-alive policy.
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let command = format!(
        "if [ \"$(id -u)\" = 0 ]; then /usr/bin/luna-send -n 1 -w 4000 {uri} {}; else printf '%s\\n' '{{\"returnValue\":false,\"errorText\":\"Homebrew Channel needs root access\"}}'; fi",
        quote(&payload.to_string())
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    command_reply(&envelope)
}

fn inventory(storage: &mut usb::Storage) -> Result<(Inventory, Option<String>), String> {
    let apps = normalize_apps(&inventory_read(
        "luna://com.webos.applicationManager/listApps",
        "apps",
    )?)?;
    let inputs = input_inventory(storage);
    match inputs {
        Ok(inputs) => {
            eprintln!(
                "Luma TV inventory: {} apps, {} inputs",
                apps.len(),
                inputs.len()
            );
            Ok((Inventory { apps, inputs }, None))
        }
        Err(error) => Ok((
            Inventory {
                apps,
                inputs: vec![],
            },
            Some(format!("Inputs could not be refreshed: {error}")),
        )),
    }
}

fn input_inventory(storage: &mut usb::Storage) -> Result<Vec<Input>, String> {
    let mut inputs = inventory_read("luna://com.webos.service.eim/getAllInputStatus", "devices")
        .and_then(|raw| normalize_inputs(&raw))?;
    inputs.extend_from_slice(storage.refresh());
    Ok(inputs)
}

fn title(value: Option<&str>, fallback: &str) -> String {
    let clean: String = value
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    if clean.trim().is_empty() {
        fallback.into()
    } else {
        clean.trim().into()
    }
}

pub fn normalize_apps(raw: &Value) -> Result<Vec<App>, String> {
    let entries = raw
        .as_array()
        .filter(|a| a.len() <= 1000)
        .ok_or("Invalid app inventory")?;
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for entry in entries {
        let Some(id) = entry
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| valid_app_id(id))
        else {
            continue;
        };
        let live = id == "com.webos.app.livetv";
        let visible = entry.get("visible");
        if id == APP_ID
            || id == "com.luma.native"
            || id == "com.luma.launcher"
            || id == "com.luma.launcher.native"
            || is_home_id(id)
            || id.starts_with("com.webos.app.hdmi")
            || id.starts_with("com.webos.app.externalinput.")
            || (!live && (visible == Some(&json!(false)) || visible == Some(&json!("false"))))
            || (!live
                && ["com.webos.", "com.palm.", "com.lge."]
                    .iter()
                    .any(|prefix| id.starts_with(prefix))
                && visible != Some(&json!(true)))
            || !seen.insert(id)
        {
            continue;
        }
        let mut app = App::new(id, &title(entry.get("title").and_then(Value::as_str), id));
        app.icon = Some(app_artwork::Source::new(id, entry));
        apps.push(app);
    }
    apps.sort_by_key(|a| a.title.to_lowercase());
    Ok(apps)
}

/// Whether the HDMI driver has a picture on this port. A cable may have power with its device off.
fn hdmi_picture(number: u8) -> bool {
    let file = format!("/proc/lgtv-driver/hdmi_status/hdmi.p{}", number - 1);
    std::fs::read(file).is_ok_and(|text| driver_picture(&String::from_utf8_lossy(&text)))
}
pub fn driver_picture(text: &str) -> bool {
    let is = |key: &str| {
        text.lines()
            .filter_map(|line| line.trim().strip_prefix(key)?.strip_prefix(':'))
            .filter_map(|n| n.trim().parse::<u32>().ok())
            .any(|n| n > 0)
    };
    // The size of the picture is 0 until the input is opened once after the TV starts.
    is("phy_lock_status")
}

/// LGIPTV fills in what the provider leaves out of its episodes with the owner's own TMDB key. Only
/// the user of that app can read it, and it goes when the key does.
#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
pub fn share_tmdb_key(key: &str) {
    use std::io::Write;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, fchown};
    let folder = std::path::Path::new("/media/developer/com.sharktie.iptv/dados");
    let file = folder.join("tmdb_key.json");
    let share = || -> std::io::Result<()> {
        let Ok(owner) = std::fs::metadata(folder) else {
            return Ok(());
        };
        if key.trim().is_empty() {
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let text = json!(key.trim()).to_string();
        if std::fs::read(&file).is_ok_and(|old| old == text.as_bytes()) {
            return Ok(());
        }
        // LGIPTV clears what is left of these when it opens.
        let part = folder.join("tmdb_key.tmp-monsluma");
        let _ = std::fs::remove_file(&part);
        // A new file only: this runs as root in a folder that belongs to the app.
        let mut new = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&part)?;
        new.write_all(text.as_bytes())?;
        fchown(&new, Some(owner.uid()), Some(owner.gid()))?;
        std::fs::rename(&part, &file)
    };
    if let Err(error) = share() {
        eprintln!("LGIPTV key: {error}");
    }
}

pub fn normalize_inputs(raw: &Value) -> Result<Vec<Input>, String> {
    let entries = raw
        .as_array()
        .filter(|a| a.len() <= 128)
        .ok_or("Invalid input inventory")?;
    let mut inputs = Vec::new();
    for entry in entries {
        let Some(id) = entry.get("appId").and_then(Value::as_str) else {
            continue;
        };
        let Some(number) = id
            .strip_prefix("com.webos.app.hdmi")
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|n| *n > 0 && *n < 100)
        else {
            continue;
        };
        if id != format!("com.webos.app.hdmi{number}")
            || entries
                .iter()
                .filter(|e| e.get("appId").and_then(Value::as_str) == Some(id))
                .count()
                != 1
        {
            continue;
        }
        if entry
            .get("id")
            .is_some_and(|v| v != &format!("HDMI_{number}"))
        {
            continue;
        }
        if entry
            .get("port")
            .is_some_and(|v| v != &json!(number) && v != &number.to_string())
        {
            continue;
        }
        let port = format!("HDMI {number}");
        inputs.push(Input {
            id: id.into(),
            title: title(entry.get("label").and_then(Value::as_str), &port),
            port,
            // webOS 5 does not say; the driver does.
            signal: if hdmi_picture(number) {
                Some(true)
            } else {
                entry.get("hdmiSignalExist").and_then(Value::as_bool)
            },
            // Some firmware reports `connected: true` for every existing port;
            // `hdmiPlugIn` is the actual cable state where it is provided.
            connected: entry
                .get("hdmiPlugIn")
                .and_then(Value::as_bool)
                .or_else(|| entry.get("connected").and_then(Value::as_bool)),
        });
    }
    Ok(inputs)
}

#[cfg(test)]
mod update_argument_tests {
    use super::*;

    #[test]
    fn installer_variables_are_escaped_and_printf_formats_are_preserved() {
        let script = include_str!("../tv/self-update.sh");
        let argument = update_argument(script);
        assert!(argument.contains("$${#ATTEMPT}"));
        assert!(argument.contains("$$(date +%T)"));
        assert!(argument.contains("$$IPK"));
        assert!(argument.contains("%s"));
        assert!(!argument.contains("%%s"));
    }

    #[test]
    fn exec_shell_preserves_systemd_escapes_and_argument_boundaries() {
        for value in [
            include_str!("../tv/self-update.sh"),
            "path with 'quotes' and $VARIABLE ${BRACES} $(command) %n %% \\slashes",
        ] {
            let output = std::process::Command::new("/bin/sh")
                .args(["-c", &format!("printf '%s' {}", update_argument(value))])
                .output()
                .unwrap();
            assert!(output.status.success());
            let argument = String::from_utf8(output.stdout).unwrap();
            assert_eq!(argument, value.replace('$', "$$"));
            // systemd reduces each escaped dollar pair, leaving expansion to /bin/sh.
            assert_eq!(argument.replace("$$", "$"), value);
        }
    }
}

#[cfg(test)]
mod home_identity_tests {
    use super::*;
    #[test]
    fn a_refused_direct_launch_falls_back_but_a_timeout_is_not_repeated() {
        assert!(!needs_elevated_retry(&Ok(json!({"returnValue": true}))));
        assert!(needs_elevated_retry(&Err("uri: Denied method call".into())));
        assert!(!needs_elevated_retry(&Err(format!("uri: {TIMED_OUT}"))));
        assert!(include_str!("luna.rs").contains(&format!("Err(\"{TIMED_OUT}\".into())")));
    }

    #[test]
    fn executable_identity_has_priority_over_conflicting_launch_metadata() {
        assert_eq!(
            home_identity(
                Some(std::path::Path::new(LG_HOME_EXE)),
                Some(&json!({"appId": FULL_HOME_ID}))
            ),
            HOME_ID
        );
        assert_eq!(
            home_identity(
                Some(std::path::Path::new("/usr/bin/com.webos.app.fullhome")),
                Some(&json!({"nid": HOME_ID}))
            ),
            FULL_HOME_ID
        );
        assert_eq!(
            home_identity(None, Some(&json!({"appId": FULL_HOME_ID}))),
            FULL_HOME_ID
        );
        assert_eq!(
            home_identity(None, Some(&json!({"nid": FULL_HOME_ID}))),
            FULL_HOME_ID
        );
        assert_eq!(
            home_identity(None, Some(&json!({"nid": "other.app"}))),
            HOME_ID
        );
        assert_eq!(home_identity(None, None), HOME_ID);
    }
    #[test]
    fn both_home_variants_are_hidden_from_application_inventory() {
        let raw = json!([{"id":HOME_ID,"title":"Home","visible":true}, {"id":FULL_HOME_ID,"title":"Home","visible":true}]);
        assert!(normalize_apps(&raw).unwrap().is_empty());
    }
}
