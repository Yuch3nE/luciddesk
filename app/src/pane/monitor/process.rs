//! Private same-build IPC. The parent plugin persists configuration; child EOF closes the UI.
//! Startup sends Config; presentation and snap peers can change without reconfiguring the renderer.
use super::super::*;
use super::Preferences;
use luciddesk_core::PanelTheme;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Config {
    #[serde(default)]
    desktop_hidden: bool,
    #[serde(default)]
    app_theme: PanelTheme,
    #[serde(default)]
    immersive_menu: bool,
    panel: Panel,
    options: luciddesk_core::PaneOptions,
    preferences: Preferences,
    language: String,
    #[serde(default)]
    graphics: luciddesk_core::GraphicsPreferences,
    font: String,
    flags: [bool; 4],
    system_corners: interface_flags::SystemCorners,
    snap_gap: u32,
    snap_peers: SnapPeers,
}
/// Handles let the renderer query current bounds even if a peer moves, folds or hides.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct SnapPeers {
    host_pid: u32,
    panes: Vec<isize>,
}
impl SnapPeers {
    fn capture(views: &[View]) -> Self {
        #[cfg(test)]
        tests::PEER_CAPTURES.update(|count| count + 1);
        Self {
            host_pid: std::process::id(),
            panes: views.iter().map(|v| v.window.hwnd() as isize).collect(),
        }
    }
}
#[derive(Serialize, Deserialize)]
enum Update {
    Configure(Box<Config>),
    DesktopVisibility(bool),
    SnapPeers(SnapPeers),
    SnapSettings { enabled: bool, gap: u32 },
}
#[derive(Clone, Serialize, Deserialize)]
struct WindowOptions {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    collapsed: bool,
    locked: bool,
    always_on_top: bool,
    auto_hide: bool,
}
impl WindowOptions {
    fn from_panel(p: &Panel) -> Self {
        let r = p.rect();
        Self {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
            collapsed: p.collapsed(),
            locked: p.locked(),
            always_on_top: p.always_on_top(),
            auto_hide: p.auto_hide(),
        }
    }
}
impl Config {
    fn capture(s: &PaneApp) -> Result<Self, String> {
        let value =
            crate::plugins::request(super::PLUGIN_ID, serde_json::json!({"op":"config_get"}))?;
        let window: WindowOptions =
            serde_json::from_value(value["window"].clone()).map_err(|e| e.to_string())?;
        // This ID exists only inside the child renderer, never in the user's workspace.
        let mut panel = Panel::new(
            PanelId::new(1),
            crate::i18n::text("monitor-title"),
            RectDip::from_bounds(window.x, window.y, window.width, window.height),
        );
        panel.set_monitor(true);
        panel.set_collapsed(window.collapsed);
        panel.set_locked(window.locked);
        panel.set_always_on_top(window.always_on_top);
        panel.set_auto_hide(window.auto_hide);
        let (theme, backdrop) = s.workspace.panel_defaults();
        panel.set_theme(theme);
        panel.set_backdrop(backdrop);
        Ok(Self {
            desktop_hidden: super::super::desktop_toggle::hidden(),
            app_theme: s.workspace.appearance_or_default().0,
            immersive_menu: interface_flags::immersive_menu(),
            panel,
            preferences: serde_json::from_value(value["options"].clone())
                .map_err(|e| e.to_string())?,
            options: s.workspace.pane_options(),
            language: crate::i18n::language().into(),
            graphics: s.store.graphics_preferences().map_err(|e| e.to_string())?,
            font: fonts::family(),
            snap_gap: snap::gap(),
            snap_peers: SnapPeers::capture(&s.views),
            system_corners: interface_flags::system_corners(),
            flags: [
                interface_flags::PANEL_SHADOW.get(),
                interface_flags::HEADER_DIVIDER.get(),
                interface_flags::COMPACT_MENU.get(),
                interface_flags::TITLE_EMOJI.get(),
            ],
        })
    }
}
type Devices = [Vec<(String, String)>; 3];
#[derive(Clone, Default, Serialize, Deserialize)]
struct Inventory {
    devices: Devices,
    gpu_aliases: HashMap<String, String>,
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Devices(Inventory),
    Ready(isize),
    Panel(Panel),
    Settings,
    Closed,
    Error(String),
}
fn write_json(output: &mut impl Write, value: &impl Serialize) -> Result<(), String> {
    // ChildStdin is unbuffered. Send the whole line together, including its delimiter.
    let mut line = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    line.push(b'\n');
    output
        .write_all(&line)
        .and_then(|_| output.flush())
        .map_err(|e| e.to_string())
}
fn emit(value: Reply) {
    let _ = write_json(&mut std::io::stdout().lock(), &value);
}
thread_local! { static PUBLISHED: RefCell<Option<Panel>> = const { RefCell::new(None) }; }
static CHILD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(super) fn publish_devices() {
    if !CHILD.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    thread_local! { static LAST: RefCell<serde_json::Value> = const { RefCell::new(serde_json::Value::Null) }; }
    if let Ok(value) =
        crate::plugins::request(super::PLUGIN_ID, serde_json::json!({"op":"devices"}))
    {
        LAST.with(|last| {
            if *last.borrow() != value {
                if let Ok(devices) = Inventory::deserialize(&value) {
                    emit(Reply::Devices(devices));
                }
                *last.borrow_mut() = value;
            }
        });
    }
}
pub(in crate::pane) fn emit_settings() {
    emit(Reply::Settings);
}
pub(in crate::pane) fn publish(state: &Rc<RefCell<PaneApp>>, id: PanelId) {
    if !CHILD.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let state = state.borrow();
    if let Some(panel) = state.workspace.panel(id) {
        publish_panel(panel);
    } else {
        emit(Reply::Closed);
        windows_window::quit();
    }
}

pub(in crate::pane) fn publish_panel(panel: &Panel) {
    if !CHILD.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    PUBLISHED.with(|last| {
        if last.borrow().as_ref() != Some(panel) {
            emit(Reply::Panel(panel.clone()));
            *last.borrow_mut() = Some(panel.clone());
        }
    });
}

struct Process {
    child: Option<Child>,
    job: Option<OwnedHandle>,
    input: Option<ChildStdin>,
    reader: Option<std::thread::JoinHandle<()>>,
    replies: mpsc::Receiver<Reply>,
    config: Config,
    hwnd: isize,
    devices: Inventory,
}
impl Process {
    fn configure(&mut self, config: Config) -> Result<(), String> {
        if self.config != config {
            let input = self.input.as_mut().ok_or("Monitor input closed")?;
            write_json(input, &Update::Configure(Box::new(config.clone())))?;
            self.config = config;
        }
        Ok(())
    }

    fn desktop_visibility(&mut self, hidden: bool) -> Result<(), String> {
        if self.config.desktop_hidden != hidden {
            let input = self.input.as_mut().ok_or("Monitor input closed")?;
            write_json(input, &Update::DesktopVisibility(hidden))?;
            self.config.desktop_hidden = hidden;
        }
        Ok(())
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        self.input.take();
        if let Some(mut child) = self.child.take() {
            finish_renderer(&mut child, self.job.take(), Duration::from_secs(2));
        }
        // A blocked decoder must not extend the renderer shutdown deadline.
        if let Some(reader) = self.reader.take() && reader.is_finished() {
            let _ = reader.join();
        }
    }
}

fn own_renderer(child: &Child) -> Result<OwnedHandle, String> {
    use windows_sys::Win32::System::JobObjects::*;
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() { return Err(std::io::Error::last_os_error().to_string()); }
        let job = OwnedHandle::from_raw_handle(raw);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(raw, JobObjectExtendedLimitInformation,
            (&raw const limits).cast(), size_of_val(&limits) as u32) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(job)
    }
}

fn finish_renderer(child: &mut Child, job: Option<OwnedHandle>, grace: Duration) {
    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
    let handle = child.as_raw_handle();
    if unsafe { WaitForSingleObject(handle, grace.as_millis() as u32) } == WAIT_OBJECT_0 {
        if let Ok(Some(status)) = child.try_wait() && !status.success() {
            luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error,
                "monitor.process", "Monitor process exited: {status}");
        }
        return;
    }
    // Only the owned renderer is terminated. Wait for Windows to release its image.
    let _ = child.kill();
    drop(job);
    if unsafe { WaitForSingleObject(handle, 1_000) } != WAIT_OBJECT_0 {
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn,
            "monitor.process", "Monitor renderer did not exit before shutdown");
    }
}
#[derive(Default)]
pub(in crate::pane) struct Manager {
    /// Present only in the child renderer.
    host_peers: Option<SnapPeers>,
    peers_dirty: bool,
    startup_deadline: Option<Instant>,
    launch: Option<Launch>,
    process: Option<Process>,
    requested: Option<Config>,
}

struct Launch {
    result: mpsc::Receiver<Result<Option<Process>, String>>,
    control: Arc<LaunchControl>,
    worker: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default)]
struct LaunchControl {
    cancelled: AtomicBool,
    writing_to: Mutex<Option<OwnedHandle>>,
}

impl LaunchControl {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        // A child that has not consumed its startup configuration can keep
        // the launch worker blocked in a pipe write. End that owned job so
        // shutdown can join the worker before returning.
        let job = self.writing_to.lock().unwrap().take();
        drop(job);
    }

    fn set_writer(&self, job: &mut Option<OwnedHandle>) -> bool {
        let mut guard = self.writing_to.lock().unwrap();
        if self.cancelled() {
            return false;
        }
        *guard = job.take();
        true
    }
}

impl Manager {
    pub(in crate::pane) fn pane_created(&mut self) {
        // A close and a create can coalesce into one wake with the same view count.
        self.peers_dirty = self.process.is_some() || self.requested.is_some();
    }

    fn sync_snapping(&mut self, views: &[View], enabled: bool, gap: u32) -> Result<(), String> {
        let Some(process) = &mut self.process else {
            return Ok(());
        };
        let config = &mut process.config;
        // Destruction already wakes the supervisor. A removal alone changes the count.
        if self.peers_dirty || config.snap_peers.panes.len() != views.len() {
            let peers = SnapPeers::capture(views);
            if peers != config.snap_peers {
                let input = process.input.as_mut().ok_or("Monitor input closed")?;
                write_json(input, &Update::SnapPeers(peers.clone()))?;
                config.snap_peers = peers;
            }
            self.peers_dirty = false;
        }
        if config.options.snap != enabled || config.snap_gap != gap {
            let input = process.input.as_mut().ok_or("Monitor input closed")?;
            write_json(input, &Update::SnapSettings { enabled, gap })?;
            config.options.snap = enabled;
            config.snap_gap = gap;
        }
        Ok(())
    }

    pub(in crate::pane) fn snap_peers(&self) -> impl Iterator<Item = HWND> + '_ {
        let host = self.host_peers.iter()
            .flat_map(|s| s.panes.iter().map(|&hwnd| (hwnd, s.host_pid)));
        let monitor = self.process.iter().filter_map(|p| Some((p.hwnd, p.child.as_ref()?.id())));
        host.chain(monitor).filter_map(|(handle, owner)| {
            let hwnd = handle as HWND;
            let mut pid = 0;
            (!hwnd.is_null() && unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) } != 0
                && pid == owner).then_some(hwnd)
        })
    }

    pub(in crate::pane) fn begin_shutdown(&mut self) {
        self.startup_deadline = None;
        self.requested = None;
        if let Some(launch) = &self.launch {
            launch.cancel();
        }
        if let Some(process) = &mut self.process {
            process.input.take();
        }
    }

    pub(in crate::pane) fn shutdown(mut self) {
        self.begin_shutdown();
        if let Some(mut launch) = self.launch.take() {
            launch.join();
            if let Ok(Ok(process)) = launch.result.try_recv() {
                drop(process);
            }
        }
        drop(self.process.take());
    }

    pub(in crate::pane) fn windows(&self) -> Vec<windows_sys::Win32::Foundation::HWND> {
        self.process
            .iter()
            .filter(|p| p.hwnd != 0)
            .map(|p| p.hwnd as _)
            .collect()
    }

    pub(in crate::pane) fn startup_deadline(&self) -> Option<Instant> {
        self.startup_deadline
    }

    fn collect_launch(&mut self, wake: &wake::Wake) -> Result<(), String> {
        let Some(launch) = self.launch.as_ref() else { return Ok(()); };
        let result = match launch.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(mpsc::TryRecvError::Disconnected) => Err("Monitor launch worker disconnected".into()),
        };
        let mut launch = self.launch.take().unwrap();
        launch.join();
        if launch.control.cancelled() {
            if let Ok(Some(process)) = result {
                self.launch = Some(Launch::retire(process, wake.clone())?);
            }
            return Ok(());
        }
        let Some(mut process) = result.inspect_err(|_| self.requested = None)? else {
            return Ok(());
        };
        if let Some(mut config) = self.requested.take() {
            let hidden = std::mem::replace(&mut config.desktop_hidden, process.config.desktop_hidden);
            let applied = if process.config == config {
                process.desktop_visibility(hidden)
            } else {
                config.desktop_hidden = hidden;
                process.configure(config)
            };
            if let Err(error) = applied {
                // Keep ownership while the failed renderer releases its image.
                self.launch = Some(Launch::retire(process, wake.clone())?);
                return Err(error);
            }
            self.process = Some(process);
        } else {
            self.launch = Some(Launch::retire(process, wake.clone())?);
        }
        Ok(())
    }

    fn poll_launch(&mut self, wake: &wake::Wake) -> Result<(), String> {
        self.collect_launch(wake)?;
        if self.launch.is_none() && self.process.is_none() && let Some(config) = self.requested.take() {
            self.start_launch(config, wake.clone())?;
        }
        Ok(())
    }

    fn start_launch(&mut self, config: Config, wake: wake::Wake) -> Result<(), String> {
        self.launch = Some(Launch::start(config.clone(), wake)?);
        self.requested = Some(config);
        Ok(())
    }

    fn stop(&mut self, wake: &wake::Wake) -> Result<(), String> {
        self.begin_shutdown();
        if let Some(process) = self.process.take() {
            self.launch = Some(Launch::retire(process, wake.clone())?);
        }
        Ok(())
    }
    fn publish_inventory(&self) {
        let devices = self
            .process
            .as_ref()
            .map(|p| p.devices.clone())
            .unwrap_or_default();
        let _ = crate::plugins::request(
            super::PLUGIN_ID,
            serde_json::json!({"op":"inventory", "devices":devices.devices, "gpu_aliases":devices.gpu_aliases}),
        );
    }
}

impl Launch {
    fn start(config: Config, wake: wake::Wake) -> Result<Self, String> {
        Self::spawn("monitor-launch", wake, move |cancelled, wake| {
            open(config, wake, Some(cancelled))
        })
    }

    fn retire(process: Process, wake: wake::Wake) -> Result<Self, String> {
        Self::spawn("monitor-cleanup", wake, move |_, _| {
            drop(process);
            Ok(None)
        })
    }

    fn spawn(
        name: &str,
        wake: wake::Wake,
        work: impl FnOnce(&LaunchControl, wake::Wake) -> Result<Option<Process>, String> + Send + 'static,
    ) -> Result<Self, String> {
        let (sender, result) = mpsc::channel();
        let control = Arc::new(LaunchControl::default());
        let worker_control = Arc::clone(&control);
        let worker = std::thread::Builder::new().name(name.into()).spawn(move || {
            let _exit = wake.on_drop();
            let sender = sender;
            let _ = sender.send(work(&worker_control, wake));
        }).map_err(|error| format!("Start {name} worker: {error}"))?;
        Ok(Self { result, control, worker: Some(worker) })
    }

    fn cancel(&self) {
        self.control.cancel();
    }

    fn join(&mut self) {
        if let Some(worker) = self.worker.take() && worker.join().is_err() {
            luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error,
                "monitor.process", "Monitor worker panicked");
        }
    }
}

impl Drop for Launch {
    fn drop(&mut self) {
        self.cancel();
        self.join();
    }
}

fn open(
    config: Config,
    wake: wake::Wake,
    control: Option<&LaunchControl>,
) -> Result<Option<Process>, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(test)]
    let executable = executable.ancestors()
        .find(|dir| matches!(dir.file_name().and_then(|name| name.to_str()), Some("deps" | "build")))
        .and_then(Path::parent)
        .ok_or("Cannot locate the Cargo profile directory for monitor process tests")?
        .join("luciddesk.exe");
    if control.is_some_and(LaunchControl::cancelled) {
        return Ok(None);
    }
    let mut child = Command::new(executable)
        .arg("--monitor-child")
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Start monitor process: {e}"))?;
    let job = match own_renderer(&child) {
        Ok(job) => job,
        Err(error) => {
            finish_renderer(&mut child, None, Duration::ZERO);
            return Err(format!("Track monitor process: {error}"));
        }
    };
    let input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (sender, replies) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let _exit = wake.on_drop();
        let sender = sender;
        for line in BufReader::new(output).lines() {
            let reply = line
                .map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()));
            match reply {
                Ok(reply) => {
                    if sender.send(reply).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = sender.send(Reply::Error(error));
                    break;
                }
            }
            wake.notify();
        }
    });
    let mut process = Process {
        child: Some(child),
        job: Some(job),
        input: Some(input),
        reader: Some(reader),
        replies,
        config,
        hwnd: 0,
        devices: Default::default(),
    };
    if control.is_some_and(|control| !control.set_writer(&mut process.job)) {
        return Ok(None);
    }
    let written = write_json(process.input.as_mut().unwrap(), &process.config);
    if let Some(control) = control {
        process.job = control.writing_to.lock().unwrap().take();
        if control.cancelled() {
            return Ok(None);
        }
    }
    written?;
    Ok(Some(process))
}

fn startup_requested(config_path: &Path) -> Result<bool, String> {
    let path = config_path.with_file_name("plugins").join(super::PLUGIN_ID).join("config.toml");
    let source = match std::fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let config = source
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    // Match the defaults of the plugin's Config and Preferences.
    let Some(options) = config.get("options") else {
        return Ok(false);
    };
    let options = options
        .as_table_like()
        .ok_or_else(|| format!("{}: options must be a TOML table", path.display()))?;
    let Some(enabled) = options.get("enabled") else {
        return Ok(true);
    };
    enabled
        .as_bool()
        .ok_or_else(|| format!("{}: options.enabled must be a boolean", path.display()))
}

pub(in crate::pane) fn schedule_startup(s: &mut PaneApp) -> Result<(), String> {
    if crate::plugins::enabled(super::PLUGIN_ID)
        && let Some(config_path) = s.store.config_path()
        && startup_requested(&config_path)?
    {
        s.monitors.startup_deadline = Some(Instant::now() + Duration::from_millis(1500));
    }
    Ok(())
}

pub(in crate::pane) fn start_when_due(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
    {
        let mut s = state.borrow_mut();
        let Some(deadline) = s.monitors.startup_deadline else { return Ok(()); };
        let now = Instant::now();
        if now < deadline {
            let desktop_visible = s.views.iter().any(|view| {
                s.workspace.panel(view.id).is_some_and(Panel::supports_tabs)
                    && visibility::drawable(view.window.hwnd().cast())
            });
            if desktop_visible {
                // Let the message loop present the just-created desktop pane first.
                s.monitors.startup_deadline = Some(deadline.min(now + Duration::from_millis(25)));
            }
            return Ok(());
        }
        s.monitors.startup_deadline = None;
    }
    configure_inner(state, true)
}

pub(in crate::pane) fn stop(state: &Rc<RefCell<PaneApp>>) {
    let mut s = state.borrow_mut();
    let wake = s.wake.clone();
    if let Err(error) = s.monitors.stop(&wake) {
        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "monitor.process", &error);
    }
}

pub(in crate::pane) fn configure(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
    configure_inner(state, false)
}

fn configure_inner(state: &Rc<RefCell<PaneApp>>, background_launch: bool) -> Result<(), String> {
    let available = super::available();
    let config = if available {
        Some(Config::capture(&state.borrow())?)
    } else {
        None
    };
    if config.as_ref().is_none_or(|c| !c.preferences.enabled) {
        stop(state);
        if available {
            state.borrow().monitors.publish_inventory();
        }
        return Ok(());
    }
    configure_enabled(state, config.unwrap(), background_launch)
}

fn configure_enabled(
    state: &Rc<RefCell<PaneApp>>,
    config: Config,
    background_launch: bool,
) -> Result<(), String> {
    let mut s = state.borrow_mut();
    let wake = s.wake.clone();
    s.monitors.startup_deadline = None;
    if let Err(error) = s.monitors.collect_launch(&wake) {
        // A fresh enable request may retry a previously failed startup.
        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "monitor.process", &error);
    }
    if let Some(process) = &mut s.monitors.process {
        return process.configure(config);
    }
    if s.monitors.launch.is_some() {
        s.monitors.requested = Some(config);
    } else if background_launch {
        s.monitors.start_launch(config, wake)?;
    } else {
        s.monitors.requested = None;
        drop(s);
        let process = open(config, wake, None)?;
        state.borrow_mut().monitors.process = process;
    }
    Ok(())
}
/// Presentation-only changes reuse the live renderer and its cached settings.
/// Do not query plugins, launch processes or reconfigure monitoring backends.
pub(in crate::pane) fn desktop_visibility(state: &Rc<RefCell<PaneApp>>, hidden: bool) -> Result<(), String> {
    let mut s = state.borrow_mut();
    if let Some(config) = &mut s.monitors.requested {
        config.desktop_hidden = hidden;
    }
    if let Some(process) = s.monitors.process.as_mut() {
        process.desktop_visibility(hidden)?;
    }
    Ok(())
}
pub(in crate::pane) fn poll(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
    {
        let mut s = state.borrow_mut();
        if s.monitor_child { return Ok(()); }
        let wake = s.wake.clone();
        s.monitors.poll_launch(&wake)?;
        if s.monitors.process.is_none() { return Ok(()); }
    }
    let mut show_settings = false;
    let mut settings_changed = false;
    let mut closed = false;
    {
        let mut s = state.borrow_mut();
        loop {
            match s.monitors.process.as_ref().unwrap().replies.try_recv() {
                Ok(Reply::Devices(devices)) => {
                    settings_changed = true;
                    s.monitors.process.as_mut().unwrap().devices = devices;
                    s.monitors.publish_inventory();
                }
                Ok(Reply::Ready(hwnd)) => {
                    s.monitors.process.as_mut().unwrap().hwnd = hwnd;
                    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Info,
                        "monitor.process", "renderer ready");
                }
                Ok(Reply::Settings) => show_settings = true,
                Ok(Reply::Panel(panel)) => {
                    crate::plugins::request(
                        super::PLUGIN_ID,
                        serde_json::json!({"op":"save_window", "window":WindowOptions::from_panel(&panel)}),
                    )?;
                    s.monitors.process.as_mut().unwrap().config.panel = panel;
                }
                Ok(Reply::Closed) => closed = true,
                Ok(Reply::Error(error)) => {
                    luciddesk_diagnostics::log(
                        luciddesk_diagnostics::Level::Error,
                        "monitor.process",
                        &error,
                    );
                    closed = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    closed = true;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if settings_changed || closed {
            if let Some(window) = &s.settings {
                unsafe {
                    InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0);
                }
            }
        }
    }
    if closed {
        stop(state);
        let mut preferences = Preferences::load()?;
        preferences.enabled = false;
        preferences.save()?;
        configure(state)?;
    } else {
        let mut s = state.borrow_mut();
        let PaneApp { monitors, views, workspace, .. } = &mut *s;
        monitors.sync_snapping(views, workspace.pane_options().snap, snap::gap())?;
    }
    if show_settings {
        settings::show_plugin(state, super::PLUGIN_ID)?;
    }
    Ok(())
}

fn apply(state: &Rc<RefCell<PaneApp>>, config: Config) -> Result<(), String> {
    apply_visibility(state, config.desktop_hidden);
    apply_settings(state, &config)
}

fn apply_visibility(state: &Rc<RefCell<PaneApp>>, hidden: bool) {
    let windows: Vec<_> = state.borrow().views.iter().map(|v| v.window.hwnd().cast()).collect();
    super::super::desktop_toggle::child_visibility(hidden, &windows);
}

fn apply_update(state: &Rc<RefCell<PaneApp>>, update: Update) -> Result<(), String> {
    match update {
        Update::Configure(config) => apply(state, *config),
        Update::DesktopVisibility(hidden) => {
            apply_visibility(state, hidden);
            Ok(())
        }
        Update::SnapPeers(peers) => {
            state.borrow_mut().monitors.host_peers = Some(peers);
            Ok(())
        }
        Update::SnapSettings { enabled, gap } => {
            let mut s = state.borrow_mut();
            if snap::gap() != gap {
                snap::save_gap(&s.store, gap)?;
            }
            let mut options = s.workspace.pane_options();
            options.snap = enabled;
            s.workspace.set_pane_options(options);
            Ok(())
        }
    }
}

fn apply_settings(state: &Rc<RefCell<PaneApp>>, config: &Config) -> Result<(), String> {
    let id = config.panel.id();
    native_graphics::configure(config.graphics.clone());
    let initial = state.borrow().views.is_empty();
    let rect_changed;
    let fold_change;
    {
        let mut s = state.borrow_mut();
        let old = s.workspace.panel(id);
        rect_changed = old.is_none_or(|p| p.rect() != config.panel.rect());
        fold_change = old.and_then(|p| events::FoldChange::between(p, &config.panel));
        s.store
            .save_preference("language", &config.language)
            .map_err(|e| e.to_string())?;
        s.store
            .save_preference("ui_font_family", &config.font)
            .map_err(|e| e.to_string())?;
        crate::i18n::initialize(&s.store)?;
        fonts::load(&s.store)?;
        for (flag, value) in [
            &interface_flags::PANEL_SHADOW,
            &interface_flags::HEADER_DIVIDER,
            &interface_flags::COMPACT_MENU,
            &interface_flags::TITLE_EMOJI,
        ]
        .into_iter()
        .zip(config.flags)
        {
            flag.save(&s.store, value)?;
        }
        interface_flags::save_system_corners(&s.store, config.system_corners)?;
        interface_flags::save_immersive_menu(&s.store, config.immersive_menu)?;
        s.workspace.set_appearance_defaults(config.app_theme, config.panel.backdrop());
        s.workspace.set_pane_options(config.options);
        if snap::gap() != config.snap_gap {
            snap::save_gap(&s.store, config.snap_gap)?;
        }
        s.monitors.host_peers = Some(config.snap_peers.clone());
        if let Some(panel) = s.workspace.panel_mut(id) {
            *panel = config.panel.clone();
        } else {
            s.workspace
                .add_panel(config.panel.clone())
                .map_err(|e| e.to_string())?;
        }
        config.preferences.save()?;
    }
    if initial {
        create_view(state, id)?;
    } else {
        handle(state, id, Event::MonitorOptions(config.preferences.clone()))?;
    }
    let window = {
        let s = state.borrow();
        if !initial && let Some(change) = fold_change {
            events::sync_fold(&s, id, change);
        }
        s.views.first().map(|view| {
            let mut model = view.model.borrow_mut();
            let renamed = model.title != config.panel.title();
            if renamed {
                config.panel.title().clone_into(&mut model.title);
            }
            model.apply_appearance(config.app_theme, config.panel.theme(), config.panel.backdrop());
            model.options = config.options;
            model.locked = config.panel.locked();
            (view.window.hwnd().cast(), model.collapsed, renamed)
        })
    };
    // Native window updates may reenter callbacks; all state/model borrows end above.
    if let Some((hwnd, collapsed, renamed)) = window {
        if renamed {
            sync_window_title(state, id);
        }
        window::set_layer(hwnd, config.panel.always_on_top());
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        if rect_changed && !initial {
            let scale = crate::pane::window::common::scale(hwnd);
            let rect = config.panel.rect();
            let height = if collapsed { layout::HEADER } else { rect.height };
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    (rect.x * scale).round() as i32,
                    (rect.y * scale).round() as i32,
                    (rect.width * scale).round() as i32,
                    (height * scale).round() as i32,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
    }
    PUBLISHED.with(|last| *last.borrow_mut() = Some(config.panel.clone()));
    Ok(())
}
fn create_controller(
    state: &Rc<RefCell<PaneApp>>,
    commands: mpsc::Receiver<Result<Update, String>>,
) -> Result<windows_window::Window, String> {
    let weak = Rc::downgrade(state);
    let mut wallpaper = runtime::wallpaper_listener(state);
    let window = windows_window::Window::new("LucidDesk monitor controller")
        .size(1, 1)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .on_message(move |raw, msg, wp, lp| {
            if unsafe { luciddesk_window::visibility::defer_show(msg, lp, false) } {
                return Some(0);
            }
            if wallpaper(raw.cast(), msg, wp) {
                return Some(0);
            }
            if msg == WM_DESTROY {
                return Some(0);
            }
            if msg != wake::READY && !(msg == WM_TIMER && wp == 1) {
                return None;
            }
            let Some(state) = weak.upgrade() else {
                return Some(0);
            };
            unsafe {
                KillTimer(raw.cast(), 1);
            }
            if state.try_borrow_mut().is_err() {
                // A different child window can pump messages while it owns the
                // model. Keep commands queued and retry after that borrow ends.
                unsafe {
                    SetTimer(raw.cast(), 1, 25, None);
                }
                return Some(0);
            }
            state.borrow().wake.received();
            loop {
                match commands.try_recv() {
                    Ok(Ok(update)) => {
                        if let Err(error) = apply_update(&state, update) {
                            emit(Reply::Error(error));
                            windows_window::quit();
                        }
                    }
                    Ok(Err(error)) => {
                        emit(Reply::Error(error));
                        windows_window::quit();
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        windows_window::quit();
                        break;
                    }
                }
            }
            Some(0)
        })
        .create()
        .map_err(|e| e.to_string())?;
    wake::protect_dispatch(window.hwnd() as isize)?;
    Ok(window)
}

pub(crate) fn run() -> Result<(), String> {
    run_inner().inspect_err(|error| emit(Reply::Error(error.clone())))
}
fn run_inner() -> Result<(), String> {
    CHILD.store(true, std::sync::atomic::Ordering::Relaxed);
    let _graphics = native_graphics::GraphicsLifetime;
    // In Auto, keep this low-frequency chart off a second hardware driver heap.
    luciddesk_window::composition::prefer_warp_for_thread();
    let mut input = BufReader::new(std::io::stdin());
    let mut line = String::new();
    if input.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
        return Ok(());
    }
    let config: Config = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    if !config.panel.is_monitor() || !config.preferences.enabled {
        return Err("Invalid monitor startup configuration".into());
    }
    let (_, receiver) = mpsc::channel();
    let state = Rc::new(RefCell::new(PaneApp {
        monitors: Default::default(),
        monitor_child: true,
        sorting: Default::default(),
        preview: crate::pane::events::AppearancePreview::default(),
        wake: Default::default(),
        folders: HashMap::new(),
        folder_images: Default::default(),
        folder_entry_mode: std::cell::Cell::new(None),
        tab_models: HashMap::new(),
        settings: None,
        panel_settings: None,
        startup: crate::startup::Service::default(),
        organizer: None,
        session: None,
        pending_desktop_renames: Vec::new(),
        last_organize: None,
        drops: Vec::new(),
        runtime: None,
        workspace: Workspace::new(),
        store: WorkspaceStore::open_in_memory().map_err(|e| e.to_string())?,
        views: Vec::new(),
        images: HashMap::new(),
        receiver,
    }));
    apply(&state, config)?;
    let (sender, commands) = mpsc::channel();
    let controller = create_controller(&state, commands)?;
    let wake = state.borrow().wake.clone();
    wake.bind(controller.hwnd() as isize);
    std::thread::spawn(move || {
        let _exit = wake.on_drop();
        let sender = sender;
        for line in input.lines() {
            let config = line
                .map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()));
            if sender.send(config).is_err() {
                break;
            }
            wake.notify();
        }
    });
    emit(Reply::Ready(
        state
            .borrow()
            .views
            .first()
            .ok_or("Monitor plugin unavailable")?
            .window
            .hwnd() as isize,
    ));
    windows_window::run();
    state.borrow().wake.unbind();
    drop(controller);
    let views = std::mem::take(&mut state.borrow_mut().views);
    for view in &views {
        window::prepare_close(view.window.hwnd().cast());
    }
    drop(views);
    drop(state);
    Ok(())
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
