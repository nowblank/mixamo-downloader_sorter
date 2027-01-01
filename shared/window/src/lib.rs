//! The window of Mixamo Downloader Sorter. It's the same on every system; what differs comes in with the [`System`].

pub mod app;
mod check;
mod draw;
pub mod login;
mod look;
mod previews;
pub mod settings;
pub mod shell;
mod taskbar;

pub use app::App;

use eframe::egui;
use eframe::egui_wgpu::{WgpuSetup, wgpu};
use mds_core::system::{System, site};
use std::fs::{self, File};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

const NAME: &str = "Mixamo Downloader Sorter";
const SIMPLE: &str = "--simple-graphics";
const SMALLEST: [f32; 2] = [560.0, 480.0];
const USUAL: [f32; 2] = [1240.0, 820.0];

/// Lets a graphics chip draw, or the processor when `simple` is set or there is no chip.
fn graphics(simple: bool) -> WgpuSetup {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.power_preference = wgpu::PowerPreference::LowPower;
    if simple {
        setup.native_adapter_selector = Some(Arc::new(|all: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
            let fits = |a: &&wgpu::Adapter| surface.is_none_or(|s| a.is_surface_supported(s));
            let all: Vec<&wgpu::Adapter> = all.iter().filter(fits).collect();
            let software = all.iter().find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu);
            software.or(all.first()).map(|a| (*a).clone()).ok_or_else(|| "no way to draw was found".into())
        }));
    }
    WgpuSetup::CreateNew(setup)
}

/// Two copies would work on the same files at once.
fn only_copy(data_dir: &Path) -> Option<File> {
    fs::create_dir_all(data_dir).ok()?;
    let lock = File::options().create(true).truncate(false).read(true).write(true).open(data_dir.join("open.lock")).ok()?;
    lock.try_lock().ok()?;
    Some(lock)
}

/// Opens the program once more without the graphics chip. True when that worked.
fn try_simple_graphics(args: &[String]) -> bool {
    std::env::current_exe().is_ok_and(|me| std::process::Command::new(me).args(args).arg(SIMPLE).spawn().is_ok())
}

fn tell(text: &str) {
    rfd::MessageDialog::new().set_title(NAME).set_description(text).set_level(rfd::MessageLevel::Info).show();
}

/// Opens the window and stays until it's closed.
///
/// `--simple-graphics` draws without the graphics chip, for computers whose driver leaves the window black.
/// `--check FOLDER` downloads everything from a made-up Mixamo by itself, writes down what happened and closes.
pub fn run(mut system: System) -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let site = site();
    let check = args.iter().position(|a| a == "--check").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    if let Some(f) = &check {
        if site == mds_core::SITE {
            eprintln!("--check is only for the made-up Mixamo. Set MDS_SITE to its address.");
            return ExitCode::FAILURE;
        }
        // Nothing of a real person is touched.
        system.data_dir = f.join("app");
        system.documents = f.join("documents");
    }
    let Some(lock) = only_copy(&system.data_dir) else {
        let text = "Mixamo Downloader Sorter is already open, or its folder can't be used.";
        if check.is_some() { eprintln!("{text}") } else { tell(text) }
        return ExitCode::FAILURE;
    };
    let mut options = eframe::NativeOptions { centered: true, ..Default::default() };
    let simple = args.iter().any(|a| a == SIMPLE);
    options.wgpu_options.wgpu_setup = graphics(simple);
    let shape = settings::Settings::load(&system.data_dir).window.filter(|s| (SMALLEST[0]..20_000.0).contains(&s.width) && (SMALLEST[1]..20_000.0).contains(&s.height));
    options.viewport = egui::ViewportBuilder::default()
        .with_title(NAME)
        .with_app_id("MixamoDownloaderSorter")
        .with_inner_size(shape.map_or(USUAL, |s| [s.width, s.height]))
        .with_min_inner_size(SMALLEST)
        .with_maximized(shape.is_some_and(|s| s.maximized));
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        options.viewport = options.viewport.with_icon(icon);
    }
    let checking = check.is_some();
    let open = || {
        eframe::run_native(
            NAME,
            options,
            Box::new(|cc| {
                let app = App::new(system, site, Box::new(login::RealLogins), Arc::new(shell::RealShell), &cc.egui_ctx);
                Ok(Box::new(Window { app, check: check.map(check::Check::new), taskbar: taskbar::Taskbar::new(), title: String::new() }))
            }),
        )
    };
    let Ok(result) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(open)) else {
        // A part that is missing on a Linux system ends up here.
        let text = if cfg!(target_os = "linux") {
            "The window couldn't be opened, probably because a part of the system is missing. Install the package libxkbcommon-x11-0 (called libxkbcommon-x11 on Fedora and Arch) and try again."
        } else {
            "The app had to stop because something unexpected went wrong. Open it again. Finished downloads are kept, and the next run carries on."
        };
        if checking { eprintln!("{text}") } else { tell(text) }
        return ExitCode::FAILURE;
    };
    match result {
        Ok(()) if !checking || check::Check::passed() => ExitCode::SUCCESS,
        Ok(()) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            drop(lock); // The new copy needs the place of this one.
            if !simple && !checking && try_simple_graphics(&args) {
                return ExitCode::SUCCESS;
            }
            if !checking {
                tell(&format!("The window couldn't be opened. Updating the graphics driver usually helps.\n\n{e}"));
            }
            ExitCode::FAILURE
        }
    }
}

struct Window {
    app: App,
    check: Option<check::Check>,
    taskbar: taskbar::Taskbar,
    title: String,
}

impl eframe::App for Window {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        logic(&mut self.app, ctx);
        let part = self.app.job.as_ref().map(|_| self.app.shown.whole);
        self.taskbar.show(frame, part);
        let title = part.map_or(NAME.to_owned(), |p| format!("{}% - {NAME}", (p * 100.0) as u32));
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if let Some(c) = &mut self.check {
            c.look(&mut self.app, ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.app.draw(ui);
    }

    fn on_exit(&mut self) {
        self.app.end();
    }
}

fn logic(app: &mut App, ctx: &egui::Context) {
    app.catch_up();
    if ctx.input(|i| i.viewport().close_requested()) {
        if !app.close() {
            return ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let zoom = ctx.zoom_factor();
        app.settings.window = ctx.input(|i| {
            let (v, size) = (i.viewport(), i.viewport().inner_rect?.size() * zoom);
            let maximized = v.maximized.unwrap_or(false) || v.fullscreen.unwrap_or(false);
            // The size of a window that fills the screen says nothing about the usual one.
            let usual = app.settings.window.map_or(egui::Vec2::from(USUAL), |s| egui::vec2(s.width, s.height));
            let size = if maximized { usual } else { size };
            Some(settings::Shape { width: size.x, height: size.y, maximized })
        });
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        logic(self, ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
}
