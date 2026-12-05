#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod camera;
mod copilot;
mod csg;
mod examples;
mod expr;
mod geo;
mod hardware;
mod io;
mod llm;
mod model;
mod multiview;
mod openrouter;
mod prims;
mod render;
mod settings;
mod sketch;
mod solid;
mod store;

use eframe::egui;

fn main() -> eframe::Result<()> {
    // formforge [design.formforge] [--sample <name>] [--copilot "<prompt>"] [--copilot-model <model>]
    //           [--pictures <a.png> <b.jpg> ...]
    //           | --export-stl <out.stl> <design.formforge>
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = argv.iter().position(|a| a == "--export-stl") {
        match export_stl(&argv, i) {
            Ok(msg) => {
                println!("{msg}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("formforge --export-stl: {e}");
                std::process::exit(1);
            }
        }
    }
    let mut path = None;
    let mut sample = None;
    let mut copilot_prompt = None;
    let mut copilot_model = None;
    let mut pictures: Vec<std::path::PathBuf> = vec![];
    let mut in_pictures = false;
    let mut args = argv.into_iter();
    while let Some(a) = args.next() {
        if in_pictures && !a.starts_with("--") {
            pictures.push(a.into());
            continue;
        }
        in_pictures = false;
        match a.as_str() {
            "--pictures" => in_pictures = true,
            "--sample" => sample = args.next(),
            "--copilot" => copilot_prompt = args.next(),
            "--copilot-model" => copilot_model = args.next(),
            _ => path = Some(std::path::PathBuf::from(a)),
        }
    }
    let mut viewport = egui::ViewportBuilder::default().with_inner_size([1480.0, 880.0]).with_min_inner_size([1000.0, 620.0]).with_title("FormForge");
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/formforge-256.png")) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, depth_buffer: 24, multisampling: 4, renderer: eframe::Renderer::Glow, centered: true, ..Default::default() };
    eframe::run_native(
        "FormForge",
        options,
        Box::new(move |cc| {
            let mut a = app::App::new(cc, path, sample, copilot_prompt, copilot_model);
            if !pictures.is_empty() {
                a.open_pictures(&cc.egui_ctx, &pictures);
            }
            Ok(Box::new(a))
        }),
    )
}

/// `formforge design.formforge --export-stl out.stl` (or `--sample <name>` instead of a file):
/// builds the design and writes every visible body, posed by its joints, without a window.
fn export_stl(argv: &[String], i: usize) -> Result<String, String> {
    let out = argv.get(i + 1).filter(|a| !a.starts_with("--")).ok_or("give an .stl path after --export-stl")?;
    let doc = if let Some(k) = argv.iter().position(|a| a == "--sample") {
        let name = argv.get(k + 1).ok_or("give a sample name after --sample")?;
        examples::sample(name).ok_or_else(|| format!("no sample called {name}"))?
    } else {
        let file = argv.iter().enumerate().find(|(k, a)| *k != i && *k != i + 1 && !a.starts_with("--")).map(|(_, a)| std::path::PathBuf::from(a)).ok_or("give a .formforge file to export")?;
        model::Document::load(&file)?
    };
    let m = model::replay(&doc);
    if let Some((id, e)) = m.errors.iter().next() {
        let name = doc.feature(*id).map(|f| f.name.clone()).unwrap_or_default();
        return Err(format!("{name}: {e}"));
    }
    let pose = model::pose(&doc);
    let mut all = geo::Geo::default();
    for b in &m.bodies {
        if doc.appearance.get(&b.id).is_some_and(|a| !a.visible) {
            continue;
        }
        let mut g = (*b.geo).clone();
        g.attrs.clear();
        if let Some(x) = pose.get(&b.id) {
            g.transform(*x);
        }
        all.merge(&g);
    }
    io::write_atomic(std::path::Path::new(out), &io::export_stl(&all)).map_err(|e| format!("could not write {out}: {e}"))?;
    Ok(format!("wrote {out}: {} bodies, {} triangles", m.bodies.len(), all.triangles().len()))
}
