#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(float_literal_f32_fallback)]

use atsim::app::App;
use eframe::egui;

/// Значок приложения рисуется программно (без внешних ресурсов): синий квадрат,
/// корпус микросхемы с выводами и янтарный индикатор в центре.
fn make_icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    let mut put = |x: usize, y: usize, c: [u8; 4]| {
        if x < n && y < n {
            let i = (y * n + x) * 4;
            rgba[i..i + 4].copy_from_slice(&c);
        }
    };
    let r = 14.0f32;
    let top = [0.0f32, 103.0, 192.0];
    let bot = [32.0f32, 140.0, 232.0];
    for y in 0..n {
        for x in 0..n {
            let fx = x as f32 + 0.5 - n as f32 * 0.5;
            let fy = y as f32 + 0.5 - n as f32 * 0.5;
            let qx = fx.abs() - (n as f32 * 0.5 - r);
            let qy = fy.abs() - (n as f32 * 0.5 - r);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            if d <= 0.5 {
                let t = y as f32 / n as f32;
                put(
                    x,
                    y,
                    [
                        (top[0] * (1.0 - t) + bot[0] * t) as u8,
                        (top[1] * (1.0 - t) + bot[1] * t) as u8,
                        (top[2] * (1.0 - t) + bot[2] * t) as u8,
                        255,
                    ],
                );
            }
        }
    }
    // Корпус микросхемы со срезанными углами.
    for y in 18..46 {
        for x in 18..46 {
            let corner = (x < 20 || x >= 44) && (y < 20 || y >= 44);
            if !corner {
                put(x, y, [24, 30, 40, 255]);
            }
        }
    }
    for i in 22..43 {
        put(i, 22, [66, 80, 100, 255]);
        put(i, 43, [66, 80, 100, 255]);
        put(22, i, [66, 80, 100, 255]);
        put(43, i, [66, 80, 100, 255]);
    }
    // Выводы: по четыре с каждой стороны.
    for i in 0..4 {
        let p = 23 + i * 6;
        for k in 10..18 {
            for w in 0..2 {
                put(p + w, k, [233, 239, 246, 255]);
                put(p + w, n - 1 - k, [233, 239, 246, 255]);
                put(k, p + w, [233, 239, 246, 255]);
                put(n - 1 - k, p + w, [233, 239, 246, 255]);
            }
        }
    }
    // Янтарный «светодиод» в центре кристалла.
    for y in 26..39 {
        for x in 26..39 {
            let dx = x as f32 - 32.0;
            let dy = y as f32 - 32.0;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= 5.5 {
                let c = if dist <= 3.6 { [255, 205, 80, 255] } else { [255, 170, 40, 255] };
                put(x, y, c);
            }
        }
    }
    egui::IconData {
        rgba,
        width: n as u32,
        height: n as u32,
    }
}

fn main() -> eframe::Result<()> {
    let title = format!("ATSim {} — отладчик AVR (ATtiny13 / ATmega8)", atsim::VERSION);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1100.0, 700.0])
            .with_title(title)
            .with_icon(make_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "ATSim",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
