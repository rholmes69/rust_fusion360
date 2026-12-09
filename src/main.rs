#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bom;
mod camera;
mod copilot;
mod csg;
mod examples;
mod expr;
mod geo;
mod hardware;
mod ik;
mod io;
mod llm;
mod mcp;
mod model;
mod motion;
mod multiview;
mod openrouter;
mod print;
mod prims;
mod render;
mod settings;
mod shell;
mod sketch;
mod solid;
mod store;
mod printable;
mod printer;
mod cc2;
mod history;
mod sdcp;
mod slicer;
mod split;
mod theme;
mod three_mf;

use eframe::egui;

fn main() -> eframe::Result<()> {
    // formforge [design.formforge] [--sample <name>] [--copilot "<prompt>"] [--copilot-model <model>]
    //           [--pictures <a.png> <b.jpg> ...] [--print] [--motion] [--arm] [--parts]
    //           | --export-stl <out.stl> <design.formforge>
    //           | --export-3mf <out.3mf> <design.formforge> [--lay-out]
    //           | --print-check <design.formforge>
    //           | --export-plates <folder> <design.formforge> [--copies N]
    //           | --slice-plates <folder> <design.formforge> [--copies N]   (export and slice each plate)
    //           | --printer-status   (one read of the printer's status, if the connection is on)
    //           | [--plate] [--copies N] [--slice]   (open the Plate window; --slice slices plate 1)
    //           | [--printer] [--camera]   (open the Printer / Camera window)
    //           | [--print-plate]   (slice plate 1 and open the print confirmation; nothing is sent without a click)
    //           | [--select <feature name>]   (select a feature in the timeline)
    //           | --collisions <design.formforge>
    //           | --bom <design.formforge>   | --drawing <out.svg> <design.formforge>
    //           | --mcp [design.formforge] [--mcp-write]   (MCP server on stdio, no window)
    //           | --generate-arm <out.formforge> [--links 120,100] [--servo MG996R] [--payload 100]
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
    if let Some(i) = argv.iter().position(|a| a == "--generate-arm") {
        match generate_arm_cli(&argv, i) {
            Ok(msg) => {
                println!("{}", msg.trim_end());
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("formforge --generate-arm: {e}");
                std::process::exit(1);
            }
        }
    }
    if argv.iter().any(|a| a == "--mcp") {
        let path = argv.iter().find(|a| !a.starts_with("--")).map(std::path::PathBuf::from);
        let doc = match &path {
            Some(p) => match model::Document::load(p) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("formforge --mcp: {e}");
                    std::process::exit(1);
                }
            },
            None => model::Document::default(),
        };
        let mut host = mcp::Headless { doc, path, writes: argv.iter().any(|a| a == "--mcp-write") };
        mcp::serve_stdio(&mut host);
        std::process::exit(0);
    }
    if argv.iter().any(|a| a == "--printer-status") {
        println!("{}", sdcp::status_report(true));
        std::process::exit(0);
    }
    if let Some(i) = argv.iter().position(|a| a == "--export-3mf" || a == "--export-plates" || a == "--slice-plates" || a == "--print-check" || a == "--collisions" || a == "--bom" || a == "--drawing") {
        match print_cli(&argv, i) {
            Ok(msg) => {
                println!("{}", msg.trim_end());
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("formforge {}: {e}", argv[i]);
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
    let mut open_print = false;
    let mut open_motion = false;
    let mut open_arm = false;
    let mut open_bom = false;
    let mut open_plate = false;
    let mut slice_now = false;
    let mut open_printer = false;
    let mut open_camera = false;
    let mut print_now = false;
    let mut copies = 0u32;
    let mut select: Option<String> = None;
    let mut args = argv.into_iter();
    while let Some(a) = args.next() {
        if in_pictures && !a.starts_with("--") {
            pictures.push(a.into());
            continue;
        }
        in_pictures = false;
        match a.as_str() {
            "--pictures" => in_pictures = true,
            "--print" => open_print = true,
            "--motion" => open_motion = true,
            "--arm" => open_arm = true,
            "--parts" => open_bom = true,
            "--plate" => open_plate = true,
            "--slice" => slice_now = true,
            "--printer" => open_printer = true,
            "--camera" => open_camera = true,
            "--print-plate" => print_now = true,
            "--select" => select = args.next(),
            "--copies" => copies = args.next().and_then(|n| n.parse().ok()).unwrap_or(1),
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
            a.motion.open = open_motion;
            a.arm.open = open_arm;
            a.bom.open = open_bom;
            a.plate.open = open_plate || slice_now || print_now;
            a.plate.slice_on_start = slice_now || print_now;
            a.plate.print_on_start = print_now;
            a.printer.open = open_printer;
            a.camera.open = open_camera;
            a.plate.default_copies = copies;
            if let Some(name) = &select {
                a.select_feature_named(name);
            }
            if open_print {
                a.print.open = true;
                a.print.highlight = true;
            }
            Ok(Box::new(a))
        }),
    )
}

/// `--generate-arm out.formforge [--links 120,100] [--servo MG996R] [--payload 100]`: writes a
/// generated arm and prints the servo torque check.
fn generate_arm_cli(argv: &[String], i: usize) -> Result<String, String> {
    let out = argv.get(i + 1).filter(|a| !a.starts_with("--")).ok_or("give a .formforge path after --generate-arm")?;
    let opt = |k: &str| argv.iter().position(|a| a == k).and_then(|j| argv.get(j + 1)).cloned();
    let mut spec = ik::ArmSpec::default();
    if let Some(l) = opt("--links") {
        spec.links = l.split(',').map(|x| x.trim().parse::<f64>().map_err(|_| format!("bad link length '{x}'"))).collect::<Result<_, _>>()?;
    }
    if let Some(s) = opt("--servo") {
        spec.servo = s;
    }
    if let Some(p) = opt("--payload") {
        spec.payload = p.parse().map_err(|_| "bad payload")?;
    }
    let doc = ik::generate(&spec)?;
    let m = model::replay(&doc);
    if let Some(e) = m.errors.values().next() {
        return Err(e.clone());
    }
    doc.save(std::path::Path::new(out))?;
    let mut s = format!("wrote {out}: {} bodies, {} joints
", m.bodies.len(), doc.joints.len());
    for l in ik::torque_check(&spec, &doc, &m) {
        s += &format!("{}: holding {:.2} kg cm, {} stall {:.1} kg cm ({:.1}x): {}
", l.joint, l.torque, spec.servo, l.stall, l.margin(), l.verdict());
    }
    Ok(s)
}

/// The design named on the command line (a file, or `--sample <name>`), skipping the
/// argument positions in `skip`.
fn cli_doc(argv: &[String], skip: &[usize]) -> Result<model::Document, String> {
    if let Some(k) = argv.iter().position(|a| a == "--sample") {
        let name = argv.get(k + 1).ok_or("give a sample name after --sample")?;
        return examples::sample(name).ok_or_else(|| format!("no sample called {name}"));
    }
    let file = argv.iter().enumerate().find(|(k, a)| !skip.contains(k) && !a.starts_with("--")).map(|(_, a)| std::path::PathBuf::from(a)).ok_or("give a .formforge file")?;
    model::Document::load(&file)
}

/// `--print-check <design>` prints the printability report; `--export-3mf <out.3mf> <design>`
/// writes one object per visible body (`--lay-out` turns and sets them out on the bed).
/// Printer limits come from the user's settings.
fn print_cli(argv: &[String], i: usize) -> Result<String, String> {
    if argv[i] == "--bom" {
        let doc = cli_doc(argv, &[i])?;
        let m = model::replay(&doc);
        return Ok(bom::to_markdown("design", &bom::bom(&doc, &m)));
    }
    if argv[i] == "--drawing" {
        let out = argv.get(i + 1).filter(|a| !a.starts_with("--")).ok_or("give an .svg path after --drawing")?;
        let doc = cli_doc(argv, &[i, i + 1])?;
        let m = model::replay(&doc);
        let title = std::path::Path::new(out).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let svg = bom::drawing_svg(&doc, &m, &title, &store::format_time(store::now()));
        io::write_atomic(std::path::Path::new(out), svg.as_bytes()).map_err(|e| format!("could not write {out}: {e}"))?;
        return Ok(format!("wrote {out}"));
    }
    if argv[i] == "--collisions" {
        let doc = cli_doc(argv, &[i])?;
        let m = model::replay(&doc);
        return Ok(motion::report_text(&doc, &m));
    }
    let s = settings::Settings::load().print;
    if argv[i] == "--print-check" {
        let doc = cli_doc(argv, &[i])?;
        let m = model::replay(&doc);
        return Ok(print::report_text(&doc, &m, &s));
    }
    if argv[i] == "--export-plates" || argv[i] == "--slice-plates" {
        return export_plates_cli(argv, i, &s);
    }
    let out = argv.get(i + 1).filter(|a| !a.starts_with("--")).ok_or("give a .3mf path after --export-3mf")?;
    let doc = cli_doc(argv, &[i, i + 1])?;
    let m = model::replay(&doc);
    if let Some((id, e)) = m.errors.iter().next() {
        let name = doc.feature(*id).map(|f| f.name.clone()).unwrap_or_default();
        return Err(format!("{name}: {e}"));
    }
    let lay_out = argv.iter().any(|a| a == "--lay-out");
    let list = print::arrange(print::bodies(&doc, &m, None), &s, lay_out);
    if list.is_empty() {
        return Err("there are no visible bodies".into());
    }
    let n = list.len();
    let off = print::off_bed(&list, &s);
    let objects: Vec<three_mf::Object> = list.into_iter().map(|b| three_mf::Object { name: b.name, geo: b.geo, material: b.material }).collect();
    io::write_atomic(std::path::Path::new(out), &three_mf::export_3mf(&objects)).map_err(|e| format!("could not write {out}: {e}"))?;
    let warn = if off.is_empty() { String::new() } else { format!("
warning: off the {:.0} x {:.0} mm bed: {}", s.bed[0], s.bed[1], off.join(", ")) };
    Ok(format!("wrote {out}: {n} objects{}{warn}", if lay_out { ", laid out for printing" } else { "" }))
}

/// `--export-plates <folder> <design> [--copies N]`: lays the visible bodies flat, packs them
/// (N copies of each) onto the printer's plates and writes `plate 1.3mf`, `plate 2.3mf`, ...
///
/// `--slice-plates` does the same and then slices each plate with Elegoo Slicer, printing the
/// time, filament and cost the slicer worked out; the G-code goes in a folder next to each 3MF.
fn export_plates_cli(argv: &[String], i: usize, s: &print::PrintSettings) -> Result<String, String> {
    let slice = argv[i] == "--slice-plates";
    let dir = argv.get(i + 1).filter(|a| !a.starts_with("--")).ok_or_else(|| format!("give a folder after {}", argv[i]))?;
    let mut skip = vec![i, i + 1];
    let mut n = 1u32;
    if let Some(k) = argv.iter().position(|a| a == "--copies") {
        n = argv.get(k + 1).and_then(|v| v.parse().ok()).ok_or("give a number after --copies")?;
        skip.extend([k, k + 1]);
    }
    let doc = cli_doc(argv, &skip)?;
    let m = model::replay(&doc);
    if let Some((id, e)) = m.errors.iter().next() {
        let name = doc.feature(*id).map(|f| f.name.clone()).unwrap_or_default();
        return Err(format!("{name}: {e}"));
    }
    let list = print::bodies(&doc, &m, None);
    let copies = list.iter().map(|b| (b.id, n)).collect();
    let (plates, too_big) = print::plates(list, &copies, s);
    if plates.is_empty() {
        return Err(if too_big.is_empty() { "there are no visible bodies".into() } else { format!("too big for the bed: {}", too_big.join(", ")) });
    }
    let dir = std::path::Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let mut out = format!("{}, {}: {} plate(s)", printer::printer_name(&s.printer), printer::material_name(&s.material), plates.len());
    for (k, p) in plates.iter().enumerate() {
        let file = dir.join(format!("plate {}.3mf", k + 1));
        let objects: Vec<three_mf::Object> = p.iter().map(|b| three_mf::Object { name: b.name.clone(), geo: b.geo.clone(), material: b.material.clone() }).collect();
        io::write_atomic(&file, &three_mf::export_3mf(&objects)).map_err(|e| format!("could not write {}: {e}", file.display()))?;
        out += &format!("\nwrote {}: {} objects", file.display(), p.len());
        for problem in print::plate_problems(p, s) {
            out += &format!("\nwarning: {problem}");
        }
        if slice {
            let set = settings::Settings::load().slicer;
            let exe = slicer::find(&set).ok_or("Elegoo Slicer is not installed (or set its path in the Plate window's Slicer settings)")?;
            let job = slicer::Job { exe, model: file.clone(), out_dir: dir.join(format!("plate {}", k + 1)), print: s.clone(), slicer: set };
            let r = slicer::slice(&job, &std::sync::atomic::AtomicBool::new(false))?;
            out += &format!(
                "\nsliced with {} in {:.0} s ({} / {} / {}): {}, {:.1} g of filament ({:.2} m), cost {:.2}, {} layers\nwrote {}",
                r.slicer,
                r.took,
                r.profiles.machine,
                r.profiles.process,
                r.profiles.filament,
                slicer::format_duration(r.stats.seconds),
                r.stats.grams,
                r.stats.filament_mm / 1000.0,
                r.stats.cost,
                r.stats.layers,
                r.gcode.display()
            );
        }
    }
    if !too_big.is_empty() {
        out += &format!("\nleft off (too big for the {:.0} x {:.0} x {:.0} mm build volume): {}", s.bed[0], s.bed[1], s.bed[2], too_big.join(", "));
    }
    Ok(out)
}

/// `formforge design.formforge --export-stl out.stl` (or `--sample <name>` instead of a file):
/// builds the design and writes every visible body, posed by its joints, without a window.
fn export_stl(argv: &[String], i: usize) -> Result<String, String> {
    let out = argv.get(i + 1).filter(|a| !a.starts_with("--")).ok_or("give an .stl path after --export-stl")?;
    let doc = cli_doc(argv, &[i, i + 1])?;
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
    if all.triangles().is_empty() {
        return Err("nothing to export: there are no visible bodies".into());
    }
    io::write_atomic(std::path::Path::new(out), &io::export_stl(&all)).map_err(|e| format!("could not write {out}: {e}"))?;
    Ok(format!("wrote {out}: {} bodies, {} triangles", m.bodies.len(), all.triangles().len()))
}
