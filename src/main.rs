#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
#[cfg(feature = "gui")]
use std::sync::atomic::Ordering;
#[cfg(feature = "gui")]
use std::sync::Arc;

use octopus_cloner::{clone_site, CloneOptions, Progress};

/// Tulis catatan startup/error ke file di samping .exe (dan Desktop sebagai
/// cadangan), supaya kegagalan membuka jendela tidak lagi diam tanpa jejak.
pub fn log_startup(msg: &str) {
    use std::io::Write;
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("octopus-cloner.log"));
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        candidates.push(
            PathBuf::from(home)
                .join("Desktop")
                .join("octopus-cloner.log"),
        );
    }
    for path in candidates {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = writeln!(f, "[OCTOPUS CLONER 0.2.0] {msg}");
            return;
        }
    }
}

fn main() {
    log_startup("Program mulai (main).");
    std::panic::set_hook(Box::new(|info| {
        log_startup(&format!("PANIC: {info}"));
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(run_cli(&args));
    }
    #[cfg(feature = "gui")]
    {
        if let Err(e) = gui::run() {
            log_startup(&format!("Gagal membuka aplikasi: {e}"));
            eprintln!("Gagal membuka aplikasi: {e}");
            std::process::exit(1);
        }
    }
    #[cfg(not(feature = "gui"))]
    {
        print_help();
    }
}

fn print_help() {
    println!(
        "OCTOPUS CLONER 0.2.0 - website cloner berbasis Rust\n\n\
         Pakai (mode CMD):\n  \
         octopus-cloner <url> [-o folder] [--depth N] [--max-files N] [--delay MS] [--no-robots] [--no-external] [--no-update]\n\n\
         Tanpa argumen, aplikasi desktop akan terbuka.\n\
         Contoh:\n  \
         octopus-cloner https://example.com -o hasil --depth 2"
    );
}

fn run_cli(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return 0;
    }
    let mut opts = CloneOptions {
        output_dir: PathBuf::from("hasil-clone"),
        ..Default::default()
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.output_dir = PathBuf::from(v);
                }
            }
            "--depth" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.max_depth = v.parse().unwrap_or(3);
                }
            }
            "--max-files" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.max_files = v.parse().unwrap_or(500);
                }
            }
            "--delay" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    opts.delay_ms = v.parse().unwrap_or(200);
                }
            }
            "--no-robots" => opts.respect_robots = false,
            "--no-external" => opts.include_external_assets = false,
            "--no-update" => opts.update_existing = false,
            other if !other.starts_with('-') && opts.start_url.is_empty() => {
                opts.start_url = other.to_string();
            }
            other => {
                eprintln!("Argumen tidak dikenal: {other}");
                print_help();
                return 2;
            }
        }
        i += 1;
    }
    if opts.start_url.is_empty() {
        print_help();
        return 2;
    }
    let cancel = AtomicBool::new(false);
    match clone_site(
        &opts,
        &mut |p| {
            if let Progress::Log(line) = p {
                println!("{line}");
            }
        },
        &cancel,
    ) {
        Ok(report) => {
            if let Some(index) = &report.index_file {
                println!("Buka hasil clone: {}", index.display());
                0
            } else {
                eprintln!("Clone selesai tapi halaman awal gagal diunduh.");
                1
            }
        }
        Err(e) => {
            eprintln!("Error: {e}");
            1
        }
    }
}

#[cfg(feature = "gui")]
mod gui {
    use super::*;
    use eframe::egui;
    use octopus_cloner::CloneReport;
    use std::sync::mpsc::{channel, Receiver, Sender};

    enum Msg {
        Log(String),
        Stats {
            done: usize,
            queued: usize,
            pages: usize,
            assets: usize,
            bytes: u64,
        },
        Done(Result<CloneReport, String>),
    }

    pub struct App {
        url: String,
        output: String,
        depth: u32,
        max_files: usize,
        delay_ms: u64,
        include_external: bool,
        respect_robots: bool,
        update_existing: bool,
        running: bool,
        log: Vec<String>,
        stats_line: String,
        receiver: Option<Receiver<Msg>>,
        cancel: Arc<AtomicBool>,
        last_index: Option<PathBuf>,
        last_output: Option<PathBuf>,
        logo: Option<egui::TextureHandle>,
    }

    fn default_output() -> String {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        let onedrive_desktop = PathBuf::from(&home).join("OneDrive").join("Desktop");
        let desktop = if onedrive_desktop.exists() {
            onedrive_desktop
        } else {
            PathBuf::from(home).join("Desktop")
        };
        desktop.join("OctopusCloner")
            .to_string_lossy()
            .into_owned()
    }

    impl App {
        fn new(cc: &eframe::CreationContext<'_>) -> Self {
            // Tema ungu efek plastik bening: dasar lavender terang,
            // kartu tembus pandang, aksen ungu glossy.
            let mut visuals = egui::Visuals::light();
            visuals.panel_fill = egui::Color32::from_rgb(237, 233, 255);
            visuals.window_fill = egui::Color32::from_rgb(237, 233, 255);
            visuals.extreme_bg_color = egui::Color32::from_rgba_unmultiplied(255, 255, 255, 145);
            visuals.selection.bg_fill = egui::Color32::from_rgb(167, 139, 250);
            visuals.widgets.inactive.bg_fill =
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 130);
            visuals.widgets.inactive.fg_stroke.color = egui::Color32::from_rgb(76, 29, 149);
            visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(221, 214, 254);
            visuals.widgets.active.bg_fill = egui::Color32::from_rgb(124, 58, 237);
            visuals.widgets.noninteractive.fg_stroke.color =
                egui::Color32::from_rgb(76, 29, 149);
            cc.egui_ctx.set_visuals(visuals);
            let logo = image::load_from_memory(include_bytes!("../assets/logo.png"))
                .ok()
                .map(|img| {
                    let rgba = img.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let color_image =
                        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    cc.egui_ctx
                        .load_texture("octopus-logo", color_image, egui::TextureOptions::LINEAR)
                });
            Self {
                url: String::new(),
                output: default_output(),
                depth: 3,
                max_files: 500,
                delay_ms: 200,
                include_external: true,
                respect_robots: true,
                update_existing: true,
                running: false,
                log: vec![
                    "OCTOPUS CLONER siap. Masukkan URL website, lalu tekan MULAI CLONE."
                        .to_string(),
                    "Gunakan untuk website milikmu sendiri atau yang kamu punya izin untuk menyalinnya."
                        .to_string(),
                ],
                stats_line: String::new(),
                receiver: None,
                cancel: Arc::new(AtomicBool::new(false)),
                last_index: None,
                last_output: None,
                logo,
            }
        }

        fn start(&mut self, ctx: &egui::Context) {
            if self.url.trim().is_empty() {
                self.log.push("URL masih kosong.".to_string());
                return;
            }
            let opts = CloneOptions {
                start_url: self.url.trim().to_string(),
                output_dir: PathBuf::from(self.output.trim()),
                max_depth: self.depth,
                max_files: self.max_files,
                delay_ms: self.delay_ms,
                include_external_assets: self.include_external,
                respect_robots: self.respect_robots,
                update_existing: self.update_existing,
            };
            let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
            self.receiver = Some(rx);
            self.cancel = Arc::new(AtomicBool::new(false));
            let cancel = self.cancel.clone();
            let ctx2 = ctx.clone();
            self.running = true;
            self.last_index = None;
            std::thread::spawn(move || {
                let tx_progress = tx.clone();
                let ctx_progress = ctx2.clone();
                let result = clone_site(
                    &opts,
                    &mut move |p| {
                        let msg = match p {
                            Progress::Log(line) => Msg::Log(line),
                            Progress::Stats {
                                done,
                                queued,
                                pages,
                                assets,
                                bytes,
                            } => Msg::Stats {
                                done,
                                queued,
                                pages,
                                assets,
                                bytes,
                            },
                        };
                        let _ = tx_progress.send(msg);
                        ctx_progress.request_repaint();
                    },
                    &cancel,
                );
                let _ = tx.send(Msg::Done(result));
                ctx2.request_repaint();
            });
        }

        fn poll(&mut self) {
            let Some(rx) = &self.receiver else { return };
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Log(line) => {
                        self.log.push(line);
                        if self.log.len() > 2000 {
                            self.log.drain(0..500);
                        }
                    }
                    Msg::Stats {
                        done,
                        queued,
                        pages,
                        assets,
                        bytes,
                    } => {
                        self.stats_line = format!(
                            "Terunduh {done} file ({pages} halaman, {assets} aset) | antre {queued} | {:.2} MB",
                            bytes as f64 / 1_048_576.0
                        );
                    }
                    Msg::Done(result) => {
                        self.running = false;
                        match result {
                            Ok(report) => {
                                self.last_output = Some(report.output_root.clone());
                                self.last_index = report.index_file.clone();
                                if report.cancelled {
                                    self.log.push("Clone dibatalkan.".to_string());
                                } else if let Some(index) = &report.index_file {
                                    self.log.push(format!(
                                        "SELESAI. Buka {} untuk melihat hasil clone offline.",
                                        index.display()
                                    ));
                                } else {
                                    self.log.push(
                                        "Selesai, tapi halaman awal gagal diunduh. Cek log di atas."
                                            .to_string(),
                                    );
                                }
                            }
                            Err(e) => self.log.push(format!("ERROR: {e}")),
                        }
                    }
                }
            }
        }
    }

    impl eframe::App for App {
        fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            self.poll();
            if self.running {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }

            egui::CentralPanel::default().show(ctx, |ui| {
                paint_plastic_background(ui);
                ui.horizontal(|ui| {
                    if let Some(logo) = &self.logo {
                        ui.image((logo.id(), egui::vec2(104.0, 104.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("OCTOPUS CLONER")
                                .size(30.0)
                                .strong()
                                .color(egui::Color32::from_rgb(109, 40, 217)),
                        );
                        ui.label(
                            egui::RichText::new(
                                "Website cloner desktop berbasis Rust — unduh website untuk dibuka offline",
                            )
                            .color(egui::Color32::from_rgb(91, 33, 182)),
                        );
                    });
                });
                ui.add_space(10.0);

                egui::Grid::new("form")
                    .num_columns(2)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("URL website");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.url)
                                .hint_text("https://contoh-website.com")
                                .desired_width(f32::INFINITY),
                        );
                        ui.end_row();

                        ui.label("Folder hasil");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.output)
                                    .desired_width(ui.available_width() - 130.0),
                            );
                            if ui.button("Pilih Folder...").clicked() {
                                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                    self.output = folder.to_string_lossy().into_owned();
                                }
                            }
                        });
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Kedalaman link:");
                    ui.add(egui::DragValue::new(&mut self.depth).range(0..=10));
                    ui.add_space(12.0);
                    ui.label("Maks file:");
                    ui.add(egui::DragValue::new(&mut self.max_files).range(10..=10000));
                    ui.add_space(12.0);
                    ui.label("Jeda request:");
                    ui.add(
                        egui::DragValue::new(&mut self.delay_ms)
                            .range(0..=5000)
                            .suffix(" ms"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut self.include_external,
                        "Ikut unduh aset dari host lain (CDN gambar/font)",
                    );
                    ui.checkbox(&mut self.respect_robots, "Hormati robots.txt");
                });
                ui.checkbox(
                    &mut self.update_existing,
                    "Lanjutkan/update: pakai ulang file yang tidak berubah di folder hasil",
                );

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if self.running {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("BERHENTI").size(17.0).strong().color(egui::Color32::WHITE),
                                )
                                .fill(egui::Color32::from_rgb(220, 38, 38))
                                .min_size(egui::vec2(220.0, 42.0)),
                            )
                            .clicked()
                        {
                            self.cancel.store(true, Ordering::Relaxed);
                        }
                        ui.spinner();
                    } else if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("MULAI CLONE").size(17.0).strong().color(egui::Color32::WHITE),
                            )
                            .fill(egui::Color32::from_rgb(124, 58, 237))
                            .min_size(egui::vec2(220.0, 42.0)),
                        )
                        .clicked()
                    {
                        self.start(ctx);
                    }

                    if let Some(index) = &self.last_index {
                        if ui.button("Buka Hasil Clone").clicked() {
                            let _ = open::that(index);
                        }
                    }
                    if let Some(folder) = &self.last_output {
                        if ui.button("Buka Folder Hasil").clicked() {
                            let _ = open::that(folder);
                        }
                    }
                });

                if !self.stats_line.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(&self.stats_line)
                            .color(egui::Color32::from_rgb(109, 40, 217)),
                    );
                }

                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("Log")
                        .strong()
                        .color(egui::Color32::from_rgb(76, 29, 149)),
                );
                // Kartu kaca ungu gelap untuk log, seperti plastik bening di atas ungu.
                egui::Frame::default()
                    .fill(egui::Color32::from_rgba_unmultiplied(59, 7, 100, 205))
                    .stroke(egui::Stroke::new(
                        1.5_f32,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 170),
                    ))
                    .corner_radius(16.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                    .id_salt("octopus-log")
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(self.log.join("\n"))
                                .monospace()
                                .size(12.0)
                                .color(egui::Color32::from_rgb(237, 233, 255)),
                        );
                        });
                    });
            });
        }
    }

    /// Latar gradasi ungu dengan kilau diagonal dan gelembung,
    /// meniru plastik bening glossy.
    fn paint_plastic_background(ui: &egui::Ui) {
        let rect = ui.max_rect();
        let painter = ui.painter_at(rect);
        let top = egui::Color32::from_rgb(245, 243, 255);
        let bottom = egui::Color32::from_rgb(196, 181, 253);
        let strips = 48;
        for i in 0..strips {
            let t = i as f32 / strips as f32;
            let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
            let color = egui::Color32::from_rgb(
                lerp(top.r(), bottom.r()),
                lerp(top.g(), bottom.g()),
                lerp(top.b(), bottom.b()),
            );
            let y0 = rect.top() + rect.height() * i as f32 / strips as f32;
            let y1 = rect.top() + rect.height() * (i + 1) as f32 / strips as f32;
            painter.rect_filled(
                egui::Rect::from_min_max(egui::pos2(rect.left(), y0), egui::pos2(rect.right(), y1)),
                0.0,
                color,
            );
        }
        // Kilau plastik diagonal.
        let gloss = egui::Color32::from_rgba_unmultiplied(255, 255, 255, 20);
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(rect.left() + rect.width() * 0.05, rect.top()),
                egui::pos2(rect.left() + rect.width() * 0.45, rect.top()),
                egui::pos2(rect.left() + rect.width() * 0.15, rect.bottom()),
                egui::pos2(rect.left() - rect.width() * 0.10, rect.bottom()),
            ],
            gloss,
            egui::Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(rect.left() + rect.width() * 0.55, rect.top()),
                egui::pos2(rect.left() + rect.width() * 0.68, rect.top()),
                egui::pos2(rect.left() + rect.width() * 0.42, rect.bottom()),
                egui::pos2(rect.left() + rect.width() * 0.32, rect.bottom()),
            ],
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 13),
            egui::Stroke::NONE,
        ));
        // Gelembung bening.
        for (fx, fy, r) in [
            (0.88, 0.14, 34.0),
            (0.94, 0.30, 18.0),
            (0.06, 0.82, 26.0),
            (0.92, 0.86, 42.0),
            (0.78, 0.62, 14.0),
        ] {
            let center = egui::pos2(
                rect.left() + rect.width() * fx,
                rect.top() + rect.height() * fy,
            );
            painter.circle_filled(
                center,
                r,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 16),
            );
            painter.circle_stroke(
                center,
                r,
                egui::Stroke::new(
                    1.5_f32,
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 80),
                ),
            );
            painter.circle_filled(
                center + egui::vec2(-r * 0.35, -r * 0.35),
                r * 0.18,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 160),
            );
        }
    }

    fn load_icon() -> egui::IconData {
        match image::load_from_memory(include_bytes!("../assets/icon.png")) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                egui::IconData {
                    width: rgba.width(),
                    height: rgba.height(),
                    rgba: rgba.into_raw(),
                }
            }
            Err(_) => egui::IconData::default(),
        }
    }

    pub fn run() -> Result<(), eframe::Error> {
        // v0.1.0 memakai renderer OpenGL (glow) dan di sebagian laptop Windows
        // jendelanya gagal dibuat lalu aplikasi tertutup diam-diam.
        // v0.1.1 mencoba wgpu (DirectX/Vulkan) dulu, lalu glow sebagai cadangan,
        // dan mencatat kegagalan ke octopus-cloner.log di samping .exe.
        let mut last_err: Option<eframe::Error> = None;
        for (name, renderer) in [
            ("wgpu", eframe::Renderer::Wgpu),
            ("glow/OpenGL", eframe::Renderer::Glow),
        ] {
            log_startup(&format!("Mencoba membuka jendela dengan renderer {name}..."));
            let options = eframe::NativeOptions {
                renderer,
                viewport: egui::ViewportBuilder::default()
                    .with_title("OCTOPUS CLONER")
                    .with_inner_size([1020.0, 760.0])
                    .with_min_inner_size([760.0, 560.0])
                    .with_icon(load_icon()),
                ..Default::default()
            };
            match eframe::run_native(
                "OCTOPUS CLONER",
                options,
                Box::new(|cc| Ok(Box::new(App::new(cc)))),
            ) {
                Ok(()) => {
                    log_startup(&format!("Jendela ditutup normal (renderer {name})."));
                    return Ok(());
                }
                Err(e) => {
                    log_startup(&format!("Renderer {name} gagal: {e}"));
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.expect("minimal satu renderer dicoba"))
    }
}
