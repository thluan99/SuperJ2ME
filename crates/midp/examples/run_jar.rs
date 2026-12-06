use std::collections::BTreeSet;
use std::path::PathBuf;
use superj2me_classfile::constant_pool::Constant;
use superj2me_classfile::jar::JarArchive;
use superj2me_classfile::parse_class;
use superj2me_midp::runner::MidletRunner;

fn scan_missing_natives(jar: &JarArchive, vm: &superj2me_vm::Vm) {
    let mut missing = BTreeSet::new();
    for bytes in jar.classes.values() {
        let Ok(cf) = parse_class(bytes) else { continue };
        for idx in 1..cf.constant_pool.len() {
            let Ok(c) = cf.constant_pool.get(idx as u16) else { continue };
            if matches!(c, Constant::Methodref { .. } | Constant::InterfaceMethodref { .. }) {
                if let Ok((cls, name, desc)) = cf.constant_pool.get_member_ref(idx as u16) {
                    if cls.starts_with("java/")
                        || cls.starts_with("javax/")
                        || cls.starts_with("com/nokia/")
                    {
                        if vm.natives.get(cls, name, desc).is_none()
                            && !(cls == "java/lang/Object" && name == "<init>" && desc == "()V")
                        {
                            missing.insert(format!("{cls}.{name}{desc}"));
                        }
                    }
                }
            }
        }
    }
    println!("\n=== Missing External API Methods ({}) ===", missing.len());
    for m in &missing {
        println!("  {m}");
    }
}

fn main() {
    let Some(jar_path) = std::env::args().nth(1) else {
        eprintln!("Usage: cargo run -p superj2me-midp --example run_jar -- <path/to/game.jar>");
        std::process::exit(1);
    };

    println!("=== Inspecting JAR: {jar_path} ===");
    let jar = match JarArchive::open(&jar_path) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("Failed to open JAR: {e}");
            std::process::exit(1);
        }
    };
    println!("Classes: {}, Resources: {}", jar.classes.len(), jar.resources.len());
    for (k, v) in &jar.manifest.entries {
        println!("  MANIFEST: {k}: {v}");
    }

    let jar_clone = jar.clone();
    let rms_root = PathBuf::from("rms_data_test");
    println!("\n=== Starting MIDlet ===");
    let mut runner = match MidletRunner::from_jar(jar, 240, 320, rms_root) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Startup error: {e}");
            std::process::exit(1);
        }
    };
    scan_missing_natives(&jar_clone, &runner.vm);

    if let Some(err) = &runner.last_error {
        println!("Init/startApp error: {err}");
    }

    for frame in 0..90 {
        runner.tick_frame();
        if let Some(err) = &runner.last_error {
            println!("Frame {frame} error: {err}\n{}", runner.vm.stack_trace());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    let stats = runner.stats();
    println!("\n=== Stats after run ===");
    println!("MIDlet: {} ({})", stats.midlet_name, stats.main_class);
    println!("Heap objects: {}, Alive threads: {}", stats.heap_objects, stats.alive_threads);

    let rgba = runner.framebuffer_rgba();
    let non_black = rgba
        .chunks_exact(4)
        .filter(|px| px[0] != 0 || px[1] != 0 || px[2] != 0)
        .count();
    println!("Non-black pixels rendered: {non_black} / {}", rgba.len() / 4);

    if !runner.vm.stdout.is_empty() {
        println!("\n=== System.out ===");
        for line in &runner.vm.stdout {
            println!("  {line}");
        }
    }
}
