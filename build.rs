// Compile proto/telemetry.proto with protox (pure Rust), so no system protoc is needed; on
// Windows builds, also build the app icon and version details into the programs.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=proto/telemetry.proto");
    let fds = protox::compile(["telemetry.proto"], ["proto"])?;
    tonic_build::configure()
        .build_server(true) // the game's side too: tests run a stand-in game (src/actions.rs)
        .build_client(true)
        // Serialize frames straight to the dashboard's JSON.
        .type_attribute(".", "#[derive(serde::Serialize)]")
        .compile_fds(fds)?;
    windows_resources()?;
    packed_data()?;
    pictures()?;
    Ok(())
}

/// The game data built into the program, gzipped into OUT_DIR/data: it's unpacked the first time it's
/// needed (built_in! in src/datapack.rs), and the program is smaller by about 3 MB.
fn packed_data() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR")?).join("data");
    std::fs::create_dir_all(&out)?;
    // the harvestable map's page (tools/build_map.py puts it there)
    let mut files = vec![("map/harvestable_map.html".to_string(), "harvestable_map.html")];
    files.extend(["names.tsv", "map-data.json", "scorg_ships.tsv", "crafting.json", "sc-refinery-prices.json", "sc-refinery-data.json", "vtol.tsv", "blueprints.tsv", "missions.json", "map-refineries.js", "rides.tsv", "wikelo.json", "items.json", "materials.json", "rs.json", "contracts.json", "keybinds.json", "qt.json", "ships.json"].map(|n| (format!("data/{n}"), n)));
    for (from, name) in files {
        println!("cargo:rerun-if-changed={from}");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(&std::fs::read(&from)?)?;
        std::fs::write(out.join(format!("{name}.gz")), gz.finish()?)?;
    }
    Ok(())
}

/// The pictures built into the program (src/pictures.rs), from tools/render_wikelo_rewards.py --app:
/// data/wikelo/<trade id>.webp (Wikelo's trades), data/craft/<item class>.webp (crafted items) and
/// data/storage/<material>.webp (the Storage page's boxes),
/// as tables in OUT_DIR/pictures.rs.
fn pictures() -> Result<(), Box<dyn std::error::Error>> {
    let mut rs = String::new();
    for (table, folder) in [("WIKELO", "data/wikelo"), ("CRAFT", "data/craft"), ("STORAGE", "data/storage")] {
        println!("cargo:rerun-if-changed={folder}");
        let dir = std::fs::canonicalize(folder)?;
        let mut names: Vec<String> = std::fs::read_dir(&dir)?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.ends_with(".webp"))
            .collect();
        names.sort();
        rs += &format!("pub static {table}: &[(&str, &[u8])] = &[\n");
        for n in &names {
            let path = dir.join(n).display().to_string().replace('\\', "/");
            rs += &format!("    ({:?}, include_bytes!({:?})),\n", n.trim_end_matches(".webp"), path);
        }
        rs += "];\n";
    }
    std::fs::write(std::path::PathBuf::from(std::env::var("OUT_DIR")?).join("pictures.rs"), rs)?;
    Ok(())
}

/// Windows (GNU toolchain): packaging/icons/star-panel.ico and the file's version details
/// ("Star-Panel") into star-panel.exe and star-panel-map.exe, via the MinGW resource compiler.
fn windows_resources() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=packaging/icons/star-panel.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return Ok(());
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR")?);
    let ico = std::fs::canonicalize("packaging/icons/star-panel.ico")?;
    let ver = std::env::var("CARGO_PKG_VERSION")?;
    let v: Vec<&str> = ver.split('.').chain(std::iter::repeat("0")).take(4).collect();
    let rc = out.join("star-panel.rc");
    std::fs::write(
        &rc,
        format!(
            "1 ICON \"{ico}\"\n\
             1 VERSIONINFO\nFILEVERSION {n}\nPRODUCTVERSION {n}\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"040904B0\"\n  BEGIN\n   \
             VALUE \"ProductName\", \"Star-Panel\\0\"\n   VALUE \"FileDescription\", \"Star-Panel: Star Citizen cockpit companion\\0\"\n   \
             VALUE \"ProductVersion\", \"{ver}\\0\"\n   VALUE \"FileVersion\", \"{ver}\\0\"\n   VALUE \"CompanyName\", \"Star-Panel\\0\"\n  END\n END\n \
             BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x409, 1200\n END\nEND\n",
            ico = ico.display().to_string().replace('\\', "/"),
            n = v.join(","),
        ),
    )?;
    let obj = out.join("star-panel-res.o");
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".into());
    let ok = std::process::Command::new(&windres).arg(&rc).arg("-O").arg("coff").arg("-o").arg(&obj).status()?.success();
    if !ok {
        return Err(format!("{windres} failed on {}", rc.display()).into());
    }
    println!("cargo:rustc-link-arg-bins={}", obj.display());
    Ok(())
}
