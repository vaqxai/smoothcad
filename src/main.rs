mod analysis;
mod app;
mod edit;
mod joins;
mod section;
mod export;
mod gl3d;
mod model;
mod smooth;
mod view2d;
mod view3d;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1500.0, 900.0]).with_title("SmoothCAD").with_icon(app_icon()),
        depth_buffer: 24,
        multisampling: 4,
        ..Default::default()
    };
    eframe::run_native("SmoothCAD", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// Native window icon: the same plan glyph as assets/favicon.svg, rasterised in code.
#[cfg(not(target_arch = "wasm32"))]
fn app_icon() -> egui::IconData {
    const N: usize = 64;
    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32, y as f32);
            let on_rect = (12.0..=52.0).contains(&fx) && (18.0..=46.0).contains(&fy)
                && ((fx - 12.0).abs() < 2.0 || (fx - 52.0).abs() < 2.0 || (fy - 18.0).abs() < 2.0 || (fy - 46.0).abs() < 2.0
                    || (fx - 25.3).abs() < 2.0 || (fx - 38.7).abs() < 2.0);
            let on_col = [12.0, 25.3, 38.7, 52.0].iter().any(|cx| (fx - cx).powi(2) + (fy - 54.0).powi(2) <= 9.0);
            let c = if on_rect || on_col { [230, 190, 110, 255] } else { [24, 28, 36, 255] };
            rgba[(y * N + x) * 4..][..4].copy_from_slice(&c);
        }
    }
    egui::IconData { rgba, width: N as u32, height: N as u32 }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;
    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().expect("no window").document().expect("no document");
        let canvas = document
            .get_element_by_id("the_canvas_id")
            .expect("missing #the_canvas_id")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("#the_canvas_id is not a canvas");
        let start = eframe::WebRunner::new()
            .start(canvas, eframe::WebOptions::default(), Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
            .await;
        if let Some(el) = document.get_element_by_id("loading") {
            match start {
                Ok(_) => el.remove(),
                Err(e) => el.set_inner_html(&format!("<p>SmoothCAD failed to start: {e:?}</p>")),
            }
        }
    });
}
