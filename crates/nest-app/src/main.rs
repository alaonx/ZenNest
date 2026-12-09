#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
mod i18n;
mod shell_ext;
mod single_instance;
mod theme;
mod updater;
mod view_1d;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use app::{StartupConfig, WorkMode, ZenNestApp};
use eframe::egui;
use single_instance::InstanceOutcome;

pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/app_icon_64.png");

fn load_system_cjk_font_bytes() -> Option<Vec<u8>> {
    #[cfg(target_os = "windows")]
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
        r"C:\Windows\Fonts\Deng.ttf",
    ];

    #[cfg(target_os = "macos")]
    let candidates = [
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
    ];

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let candidates = [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];

    for p in candidates {
        if Path::new(p).exists() {
            if let Ok(bytes) = std::fs::read(p) {
                return Some(bytes);
            }
        }
    }
    None
}

fn setup_cjk_fonts(ctx: &egui::Context) {
    if let Some(bytes) = load_system_cjk_font_bytes() {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "system_cjk".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            prop.insert(0, "system_cjk".to_owned());
        }
        if let Some(mono) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            mono.push("system_cjk".to_owned());
        }
        ctx.set_fonts(fonts);
    }
}

fn load_app_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory_with_format(APP_ICON_PNG, image::ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

fn parse_startup_args(raw_args: &[String]) -> StartupConfig {
    let mut cfg = StartupConfig {
        dark_theme: true,
        mode: WorkMode::SheetQuote,
        load_demo: false,
        open_about: false,
        initial_paths: Vec::new(),
    };

    let mut args = raw_args.iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => cfg.dark_theme = false,
            "--dark" => cfg.dark_theme = true,
            "--demo" => cfg.load_demo = true,
            "--about" => cfg.open_about = true,
            "--mode" => {
                if let Some(val) = args.next() {
                    if val.eq_ignore_ascii_case("1d") {
                        cfg.mode = WorkMode::Cutting1D;
                    } else {
                        cfg.mode = WorkMode::SheetQuote;
                    }
                }
            }
            "--mode=1d" => cfg.mode = WorkMode::Cutting1D,
            "--mode=sheet" => cfg.mode = WorkMode::SheetQuote,
            other if !other.starts_with("--") => {
                cfg.initial_paths.push(PathBuf::from(other));
            }
            _ => {}
        }
    }
    cfg
}

fn main() -> eframe::Result<()> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();

    if raw_args.iter().any(|a| a == "--register-context-menu") {
        shell_ext::attach_parent_console_if_available();
        match shell_ext::register_context_menu() {
            Ok(exe) => {
                println!(
                    "已成功注册 ZenNest Windows 右键菜单与「打开方式」(.zennest / .dxf / .dwg / 文件夹): {}",
                    exe
                );
                return Ok(());
            }
            Err(err) => {
                eprintln!("注册 ZenNest 右键菜单失败: {}", err);
                std::process::exit(1);
            }
        }
    }

    if raw_args.iter().any(|a| a == "--unregister-context-menu") {
        shell_ext::attach_parent_console_if_available();
        match shell_ext::unregister_context_menu() {
            Ok(()) => {
                println!("已成功移除 ZenNest Windows 右键菜单与「打开方式」集成。");
                return Ok(());
            }
            Err(err) => {
                eprintln!("移除 ZenNest 右键菜单失败: {}", err);
                std::process::exit(1);
            }
        }
    }

    let startup = parse_startup_args(&raw_args);

    // 单实例检查：若已有运行中的 ZenNest 窗口，自动转发待审图纸或文件夹并秒退，避免多选右键弹出多个窗口
    let instance_guard = match single_instance::acquire_or_forward(&startup.initial_paths) {
        InstanceOutcome::ForwardedToExisting => return Ok(()),
        InstanceOutcome::Primary(guard) => guard,
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ZenNest — 激光钣金审图核价与下料优化")
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([920.0, 600.0])
        .with_drag_and_drop(true);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "ZenNest",
        native_options,
        Box::new(move |cc| {
            setup_cjk_fonts(&cc.egui_ctx);
            instance_guard.attach_egui_context(cc.egui_ctx.clone());
            Ok(Box::new(ZenNestApp::new(
                &cc.egui_ctx,
                startup,
                instance_guard,
            )))
        }),
    )
}
