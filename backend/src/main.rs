//! gta6ts-core: the backend of Vice City Studio.
//!
//! One process per request. Every command prints one JSON document on stdout; progress goes to stderr as
//! `{"progress":{"phase":..,"done":..,"total":..}}` lines, and a failure prints `{"error":"..."}` on stdout and
//! exits with 1. Nothing is ever written into the game folder: scans, exports and previews go to `--work`.
//!
//! Commands (all paths absolute; `<archive>` is the archive's path relative to the game folder, e.g. `packs.rpf`;
//! `<offset>` is a resource's offset from `scan`, or its entry path from `toc`, e.g. `data.rpf/data/x.ztd`):
//!   archives        --game G
//!   toc             --game G <archive> [--out file.json] [--names names.txt] [--match-scan --work W]
//!   toc-read        --game G <archive> <entry path> --out file [--names names.txt]
//!   scan            --game G --work W <archive> [--out file.json]
//!   details         --game G --work W <archive> <offset>
//!   texture-png     --game G --work W <archive> <offset> <index> --out file.png [--max 2048] [--mip N]
//!   save-textures   --game G --work W <archive> <offset> --out folder
//!   model-glb       --game G --work W <archive> <offset>
//!   save-model      --game G --work W <archive> <offset> --out folder --name N
//!   raw             --game G --work W <archive> <offset> --out file
//!   text            --game G --work W <archive> <offset>
//!   materials       <file.glb>
//!   model-scale     <in> --virt N --scale K|x,y,z [--about own|origin|base] --out <file>   (a decoded .zdr/.zdd/.zft;
//!                   same length out)
//!   model-import    <in> --virt N --gltf edited.glb --out <file>   (vertex positions of vicerpf's glTF of <in>, edited)
//!   model-replace   <in> --virt N --gltf remodelled.glb --out <file> [--lod 0..3] [--clear]   (a new mesh, any
//!                   topology, within <in>'s room)
//!   model-edit      <in> --virt N --gltf edited.glb --out <file>   (the one of those two it takes)
//!   car-split       --game G <car.glb|.gltf|.obj> --entry levels.rpf/.../<donor>_hi.zft --donor-glb <vicerpf's glTF of it>
//!                   [--fit wheels|uniform|bounds|none] [--yaw 0..3] [--finishes '{"material":"paint|glass|...|none"}']
//!                   --out <folder>   (a car from outside the game fitted onto a donor, a glTF for each finish and door)
//!   car-materials   <car.glb|.gltf|.obj> [--yaw 0..3] [--finishes ...]   (each material and the finish it gets)
//!   car-donors      --game G <car.glb|.gltf|.obj>               (the game's cars, most alike first)
//!   vehicles        --game G                                   (every vehicle, its models and add-on parts)
//!   vehicle-paints  --game G <name>                            (the paints of its recipes)
//!   vehicle-finish  --game G <vicerpf's .glb> --entry levels.rpf/.../<name>_hi.zft --out file.glb [--paint RRGGBB]
//!                   [--rims '<json>']   (made fit to look at: paint, rims and tyres, no wiper sweep; --rims: the paints
//!                   of the rims' pieces, vehicle.rs `Rims`)
//!   vehicle-dress   --game G <car .glb> --entry levels.rpf/.../<name>_hi.zft [--from file.zft] --plan plan.json --out file.glb   (fitted.rs)
//!   part-scene      --game G <finished .glb> --entry levels.rpf/.../<name>_hi.zft [--vehicle <name>] --out file.glb
//!                   (the vehicle with a node a piece; the pieces, and where each add-on part hangs)
//!   part-source     --game G <model file | entry> [--bones a,b] --out file.glb   (a part to look at)
//!   part-build      --game G --plan plan.json --out <mod folder>   (parts moved, taken off, replaced: parts.rs, Plan)
//!   model-uv        <in> --virt N --before <glb> --gltf <glb> --out <file>   (the model with the UVs of a changed glTF)
//!   model-uv-read   <in> --virt N --before <glb> --out <glb>           (the UVs of a changed model, in its glTF)
//!   name-hash       <name>..                                   (name64, as part-scene names the add-on models)
//!   livery-guide    <entry> --game G --car car.glb --out layout.png [--from a.zft] [--hide 1,2] [--windows]: the picture liveries are laid out on
//!   livery-shop     <entry> --game G --look look.json --out p.png (a livery the shops sell in the five views: livery.rs `shop`)
//!   livery-wrap     --game G --plan plan.json --picture p.png --mask m.png (a livery in the car's own layout, as the shops' are: livery.rs `wrap`)
//!   livery-template --over layout.png --out template.png: the same, large, to paint on
//!   wheel-build     --game G --model wheel.glb --as rim_street_035|tyre_car_001 [--tyre] [--flip] [--mesh WheelLF] [--face low|high] [--paints 246,244,237]
//!                   --out <mod folder>
//!                   (a rim, or with --tyre the tyre, of a glTF in the place of that wheel model: wheel.rs)
//!   forza-wheel     <wheel.zip|car.zip> --out <glb>            (a Forza wheel, one group a material: forza.rs `wheel`)
//!   forza-car       <car.zip> [--stock <folder of the game's zips, or its zip>] --out <glb>
//!                   (the car as sold, its upgrades in a scene of their own, and what a mod changed: forza.rs, forza_parts.rs)
//!   forza-baseline  <car.zip>.. --out src/forza_stock.bin      (sizes and checksums of the game's own cars, built in)
//!   forza-inventory <car.zip>.. --out <jsonl>                  (files, scene and upgrade ids of cars, for studying them)
//!   forza-survey    <car.zip>.. --stock <folder> --out <jsonl> (every model that isn't the game's own, and how it differs)
//!   map-serve       --game G --work W                          (the world: requests on stdin, answers on stdout: map.rs)
//!   index           --game G --work W [--parts people,map]   (builds ahead what the pages build when first opened:
//!                   index.rs; `stop` on stdin stops it, exit code 3)
//!   characters      --game G --work W
//!   character-parts --game G --work W <name>
//!   face-skins      --game G --work W <name>                   (the store textures its heads are painted with: skin.rs)
//!   character-glb   --game G --work W <name> [--parts off,off,..] [--outfit N] [--no-hair]
//!                   (dressed in the colours of its outfit N, with skin and hair: people.rs)
//!   anim-dicts      --game G --work W [--find words] [--limit N]   (the clip dictionaries of anim.rpf: anim.rs)
//!   anim-clips      --game G --work W <dictionary>            (its clips: length, windows, root motion)
//!   anim-glb        --game G --work W <dictionary> <clip> --character <name> [--outfit N] [--root-motion]
//!                   [--plan plan.json] --out file.glb      (the character with the clip, as edited by the plan)
//!   anim-file       <file.glb|.gltf|.fbx>                     (its animations and bones: motion.rs)
//!   anim-build      --game G --work W --plan plan.json --out <mod folder> [--names names.txt]
//!                   (the dictionary with the plan's clips changed, as <mod>/anim.rpf/.../<name>.zcd)

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::json;

use openvi_formats as ovf;

mod anim;
mod backfire;
mod audio_file;
mod bank;
mod car_convert;
mod collision;
mod decor;
mod fabric;
mod hairdye;
mod fitted;
mod fivem;
mod forza;
mod forza_lock;
mod forza_parts;
mod forza_sound;
mod fsb5;
mod sound_files;
mod garment;
mod garment_source;
mod gtav_sound;
mod geometry_edit;
mod gltf_files;
mod grains;
mod index;
mod kit;
mod layers;
mod livery;
mod map;
mod mesh_store;
mod opus;
mod parts;
mod motion;
mod navmesh;
mod obj_glb;
mod nfs;
mod people;
mod presets;
mod shine;
mod skin;
mod sounds;
mod strands;
mod toc;
mod vehicle;
mod wear;
mod wheel;
mod xma;
mod xma_tables;

fn main() {
    // which strands a hair style is made of stands in the archive's table of contents
    let _ = sixng_core::hairlink::CONTENTS.set(toc::hashes);
    let args: Vec<String> = std::env::args().skip(1).collect();
    // a panic is told as any other error is, with where it was, or the app could only say that nothing came
    static WHERE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let (Ok(mut at), Some(l)) = (WHERE.lock(), info.location()) {
            let what = info.payload().downcast_ref::<String>().cloned().or_else(|| info.payload().downcast_ref::<&str>().map(|s| s.to_string()));
            *at = format!("{} ({}:{})", what.unwrap_or_default(), l.file().rsplit(['/', '\\']).next().unwrap_or_default(), l.line());
        }
        told(info);
    }));
    let done = std::panic::catch_unwind(|| run(&args)).unwrap_or_else(|_| Err(anyhow::anyhow!("it can't be read as it is: {}", WHERE.lock().map(|w| w.clone()).unwrap_or_default())));
    match done {
        Ok(value) => {
            println!("{value}");
        }
        Err(error) => {
            println!("{}", json!({ "error": format!("{error:#}") }));
            std::process::exit(if index::stopped() { index::STOPPED } else { 1 });
        }
    }
}

/// Writes a file aside and gives it its name once it is whole: one that is cut short would be read as if it were all.
pub(crate) fn write_whole(to: &Path, data: &[u8]) -> Result<()> {
    let aside = to.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&aside, data)?;
    Ok(std::fs::rename(&aside, to)?)
}

/// Parsed command line: positional words, `--key value` options, and bare `--flag`s.
struct Args {
    words: Vec<String>,
    opts: HashMap<String, String>,
    flags: Vec<String>,
}

const FLAGS: &[&str] = &["no-hair", "root-motion", "match-scan", "clear", "keep-unmatched", "own-uv", "tyre", "flip", "keep-side", "lamps-shut", "cutout", "joined", "collision", "new-car", "original", "windows"];

impl Args {
    fn parse(raw: &[String]) -> Result<Self> {
        let mut words = Vec::new();
        let mut opts = HashMap::new();
        let mut flags = Vec::new();
        let mut it = raw.iter();
        while let Some(arg) = it.next() {
            if let Some(key) = arg.strip_prefix("--") {
                if FLAGS.contains(&key) {
                    flags.push(key.to_string());
                } else {
                    let value = it.next().with_context(|| format!("--{key} needs a value"))?;
                    opts.insert(key.to_string(), value.clone());
                }
            } else {
                words.push(arg.clone());
            }
        }
        Ok(Self { words, opts, flags })
    }

    fn opt(&self, key: &str) -> Result<&str> {
        self.opts
            .get(key)
            .map(String::as_str)
            .with_context(|| format!("missing --{key}"))
    }

    fn path(&self, key: &str) -> Result<PathBuf> {
        Ok(PathBuf::from(self.opt(key)?))
    }

    fn word(&self, at: usize, what: &str) -> Result<&str> {
        self.words
            .get(at)
            .map(String::as_str)
            .with_context(|| format!("missing <{what}>"))
    }

    /// The resource offset at word `at`: a number, or an entry path from `toc` (resolved through the real TOC).
    fn offset(&self, at: usize) -> Result<u64> {
        let word = self.word(at, "offset")?;
        if let Ok(offset) = parse_u64(word) {
            return Ok(offset);
        }
        let game = self.path("game")?;
        let id = self.word(0, "archive")?.replace('\\', "/");
        let inner = word.replace('\\', "/");
        let inner = inner.strip_prefix(&format!("{id}/")).unwrap_or(&inner);
        let reader = toc::Reader::new(&game, self.opts.get("names").map(PathBuf::from))?;
        toc::stream_offset(&reader, &game.join(id.split('/').collect::<PathBuf>()), inner)
    }

    /// A comma-separated option; empty when it isn't given.
    fn list(&self, key: &str) -> Vec<String> {
        self.opts.get(key).map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()).unwrap_or_default()
    }

    fn flag(&self, key: &str) -> bool {
        self.flags.iter().any(|flag| flag == key)
    }
}

fn write_out(out: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out, bytes).with_context(|| format!("writing {}", out.display()))
}

fn parse_u64(text: &str) -> Result<u64> {
    let value = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => text.parse(),
    };
    value.with_context(|| format!("not a number: {text}"))
}

/// The game folder, the work folder, and the archive's full path and id (forward slashes, relative to the game).
struct Ctx {
    game: PathBuf,
    work: PathBuf,
}

impl Ctx {
    fn from(args: &Args) -> Result<Self> {
        let game = args.path("game")?;
        if !game.is_dir() {
            bail!("the game folder {} does not exist", game.display());
        }
        let work = args.path("work")?;
        std::fs::create_dir_all(&work).with_context(|| format!("cannot create {}", work.display()))?;
        Ok(Self { game, work })
    }

    fn index_dir(&self) -> PathBuf {
        self.work.join("index")
    }

    fn archive(&self, id: &str) -> Result<(PathBuf, String)> {
        let id = id.replace('\\', "/");
        let path = self.game.join(id.split('/').collect::<PathBuf>());
        if !path.is_file() {
            bail!("no archive {id} in {}", self.game.display());
        }
        Ok((path, id))
    }

    /// Scans the archive if it has no current scan (cached afterwards), reporting progress on stderr.
    fn ensure_scanned(&self, id: &str) -> Result<ovf::ArchiveScan> {
        let (path, id) = self.archive(id)?;
        ovf::scan_archive(&path, &id, &self.index_dir(), progress)
    }
}

fn progress(phase: ovf::ScanPhase, done: u64, total: u64) {
    let phase = match phase {
        ovf::ScanPhase::Carving => "carving",
        ovf::ScanPhase::Naming => "naming",
    };
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{}", json!({ "progress": { "phase": phase, "done": done, "total": total } }));
    let _ = err.flush();
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArchiveFile {
    /// Relative to the game folder, forward slashes.
    id: String,
    size: u64,
    header: Option<ovf::ArchiveHeader>,
    header_error: Option<String>,
}

/// Every `.rpf` under the game folder (the folder itself, then `pack/...`), with its plain header.
fn list_archives(game: &Path) -> Result<Vec<ArchiveFile>> {
    let mut found = Vec::new();
    let mut stack = vec![game.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&dir)?.filter_map(|entry| entry.ok()).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("rpf")) {
                let id = path
                    .strip_prefix(game)
                    .unwrap_or(&path)
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let (header, header_error) = match ovf::read_header(&path) {
                    Ok(header) => (Some(header), None),
                    Err(error) => (None, Some(format!("{error:#}"))),
                };
                found.push(ArchiveFile {
                    id,
                    size: meta.len(),
                    header,
                    header_error,
                });
            }
        }
    }
    found.sort_by(|a, b| (a.id.contains('/'), &a.id).cmp(&(b.id.contains('/'), &b.id)));
    Ok(found)
}

/// One row of the archive explorer: the scan entry plus its display type.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row<'a> {
    #[serde(flatten)]
    entry: &'a ovf::ArchiveEntry,
    type_name: &'static str,
}

fn run(raw: &[String]) -> Result<serde_json::Value> {
    let Some((command, rest)) = raw.split_first() else {
        bail!("usage: gta6ts-core <command> [args]; see the source header for the list");
    };
    let args = Args::parse(rest)?;
    Ok(match command.as_str() {
        "version" => json!({ "version": env!("CARGO_PKG_VERSION") }),

        "archives" => {
            let game = args.path("game")?;
            json!({ "archives": list_archives(&game)? })
        }

        // The real table of contents (vicerpf-core), in place of carving: every entry, exactly.
        "toc" => {
            let game = args.path("game")?;
            let id = args.word(0, "archive")?.replace('\\', "/");
            let path = game.join(id.split('/').collect::<PathBuf>());
            if !path.is_file() {
                bail!("no archive {id} in {}", game.display());
            }
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let mut rows = toc::list(&reader, &path, &id)?;
            let mut summary = toc::summarize(&rows);
            if args.flag("match-scan") {
                let ctx = Ctx::from(&args)?;
                let carved: Vec<u64> = ctx.ensure_scanned(&id)?.entries.iter().map(|e| e.offset).collect();
                toc::match_scan(&mut rows, &carved, &mut summary);
            }
            let entries: Vec<&toc::TocEntry> = rows.iter().map(|(entry, _)| entry).collect();
            match args.opts.get("out") {
                Some(out) => {
                    let out = PathBuf::from(out);
                    if let Some(parent) = out.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&out, serde_json::to_vec(&json!({ "archive": id, "summary": summary, "entries": entries }))?)?;
                    json!({ "archive": id, "summary": summary, "out": out })
                }
                None => json!({ "archive": id, "summary": summary, "entries": entries }),
            }
        }

        "toc-read" => {
            let game = args.path("game")?;
            let id = args.word(0, "archive")?.replace('\\', "/");
            let path = game.join(id.split('/').collect::<PathBuf>());
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let bytes = toc::read(&reader, &path, args.word(1, "entry path")?)?;
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &bytes)?;
            json!({ "out": out, "bytes": bytes.len() })
        }

        "index" => {
            let ctx = Ctx::from(&args)?;
            index::run(&ctx.game, &ctx.work, args.opts.get("names").map(PathBuf::from), &args.list("parts"))?
        }

        "map-serve" => {
            let ctx = Ctx::from(&args)?;
            map::serve(ctx.game, ctx.work, args.opts.get("names").map(PathBuf::from))?;
            json!({})
        }

        "scan" => {
            let ctx = Ctx::from(&args)?;
            let id = args.word(0, "archive")?;
            let scan = ctx.ensure_scanned(id)?;
            let rows: Vec<Row> = scan
                .entries
                .iter()
                .map(|entry| Row {
                    entry,
                    type_name: entry.type_name(),
                })
                .collect();
            let body = json!({ "archive": id, "coverage": scan.coverage, "entries": rows });
            match args.opts.get("out") {
                // Archives hold up to hundreds of thousands of resources: the app reads them from a file.
                Some(out) => {
                    let out = PathBuf::from(out);
                    if let Some(parent) = out.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&out, serde_json::to_vec(&body)?)?;
                    json!({ "archive": id, "coverage": scan.coverage, "count": scan.entries.len(), "out": out })
                }
                None => body,
            }
        }

        "details" => {
            let ctx = Ctx::from(&args)?;
            let (path, id) = ctx.archive(args.word(0, "archive")?)?;
            ctx.ensure_scanned(&id)?;
            serde_json::to_value(ovf::resource_details(&path, &id, &ctx.index_dir(), args.offset(1)?)?)?
        }

        "texture-png" => {
            let ctx = Ctx::from(&args)?;
            let (path, id) = ctx.archive(args.word(0, "archive")?)?;
            ctx.ensure_scanned(&id)?;
            let index: usize = args.word(2, "index")?.parse().context("<index> is not a number")?;
            let max: u32 = args.opts.get("max").map_or(Ok(2048), |v| v.parse()).context("--max")?;
            let mip = args.opts.get("mip").map(|v| v.parse::<u32>()).transpose().context("--mip")?;
            let png = ovf::texture_png(&path, &id, &ctx.index_dir(), args.offset(1)?, index, max, mip)?;
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &png)?;
            json!({ "out": out, "bytes": png.len() })
        }

        "save-textures" => {
            let ctx = Ctx::from(&args)?;
            let (path, id) = ctx.archive(args.word(0, "archive")?)?;
            ctx.ensure_scanned(&id)?;
            let offset = args.offset(1)?;
            let out = args.path("out")?;
            std::fs::create_dir_all(&out)?;
            let details = ovf::resource_details(&path, &id, &ctx.index_dir(), offset)?;
            let mut files = Vec::new();
            let mut failed = Vec::new();
            for texture in &details.textures {
                match ovf::texture_png(&path, &id, &ctx.index_dir(), offset, texture.index, u32::MAX, None) {
                    Ok(png) => {
                        let file = out.join(format!("{}.png", ovf::export::file_name(&texture.name)));
                        std::fs::write(&file, png)?;
                        files.push(file);
                    }
                    Err(error) => failed.push(json!({ "name": texture.name, "error": format!("{error:#}") })),
                }
            }
            json!({ "files": files, "failed": failed })
        }

        "model-glb" => {
            let ctx = Ctx::from(&args)?;
            let (_, id) = ctx.archive(args.word(0, "archive")?)?;
            ctx.ensure_scanned(&id)?;
            let glb = ovf::model::model_glb(&ctx.game, &ctx.work, &id, args.offset(1)?)?;
            json!({ "glb": glb })
        }

        "save-model" => {
            let ctx = Ctx::from(&args)?;
            let (_, id) = ctx.archive(args.word(0, "archive")?)?;
            ctx.ensure_scanned(&id)?;
            let key = args.offset(1)?;
            let out = args.path("out")?;
            let name = args.opt("name")?;
            std::fs::create_dir_all(&out)?;
            // a map model's key gives above its 40 bits its place in a drawable dictionary, from 1 (map.rs `model_key`)
            if key >> 40 != 0 {
                let (glb, member) = map::member_glb(&ctx.game, &ctx.work, args.word(0, "archive")?, key)?;
                let (saved, textures) = map::place_glb(&glb, &out, name)?;
                json!({ "out": saved, "member": member, "textures": textures })
            } else {
                let glb = ovf::model::model_glb(&ctx.game, &ctx.work, &id, key)?;
                let (saved, textures) = map::place_glb(&glb, &out, name)?;
                json!({ "out": saved, "member": null, "textures": textures })
            }
        }

        "raw" => {
            let ctx = Ctx::from(&args)?;
            let (path, id) = ctx.archive(args.word(0, "archive")?)?;
            ctx.ensure_scanned(&id)?;
            let bytes = ovf::resource_bytes(&path, &id, &ctx.index_dir(), args.offset(1)?)?;
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &bytes)?;
            json!({ "out": out, "bytes": bytes.len() })
        }

        "text" => {
            let ctx = Ctx::from(&args)?;
            let (path, id) = ctx.archive(args.word(0, "archive")?)?;
            ctx.ensure_scanned(&id)?;
            serde_json::to_value(ovf::resource_text(&path, &id, &ctx.index_dir(), args.offset(1)?, 4 << 20)?)?
        }

        // A same-length geometry edit: every quantized vertex buffer scaled about its own centre.
        "model-scale" => {
            let input = PathBuf::from(args.word(0, "in")?);
            let mut bytes = std::fs::read(&input).with_context(|| format!("reading {}", input.display()))?;
            let virt: usize = args.opt("virt")?.parse().context("--virt")?;
            let k: Vec<f32> = args.opt("scale")?.split(',').map(|v| v.trim().parse()).collect::<Result<_, _>>().context("--scale")?;
            let k = match k[..] {
                [k] => [k; 3],
                [x, y, z] => [x, y, z],
                _ => bail!("--scale is one factor or three (x,y,z)"),
            };
            let pivot: geometry_edit::Pivot = args.opts.get("about").map_or(Ok(geometry_edit::Pivot::Own), |s| s.parse())?;
            let before = bytes.clone();
            let report = geometry_edit::scale(&mut bytes, virt, k, pivot)?;
            geometry_edit::keep_shape(&mut bytes, virt, &before)?;
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &bytes)?;
            json!({ "out": out, "bytes": bytes.len(), "report": report })
        }

        // An edited glTF (as vicerpf converts this entry) written back into the entry: same length out.
        "model-import" => {
            let input = PathBuf::from(args.word(0, "in")?);
            let mut bytes = std::fs::read(&input).with_context(|| format!("reading {}", input.display()))?;
            let virt: usize = args.opt("virt")?.parse().context("--virt")?;
            let gltf = args.path("gltf")?;
            let glb = std::fs::read(&gltf).with_context(|| format!("reading {}", gltf.display()))?;
            let before = bytes.clone();
            let report = geometry_edit::import(&mut bytes, virt, &glb)?;
            geometry_edit::keep_shape(&mut bytes, virt, &before)?;
            ensure!(bytes.len() == before.len(), "the entry changed length");
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &bytes)?;
            json!({ "out": out, "bytes": bytes.len(), "report": report })
        }

        // Either of the two around this: `model-import` when the glTF still has the entry's own mesh, else
        // `model-replace`, with the pieces that are gone from the glTF emptied.
        "model-edit" => {
            let input = PathBuf::from(args.word(0, "in")?);
            let bytes = std::fs::read(&input).with_context(|| format!("reading {}", input.display()))?;
            let virt: usize = args.opt("virt")?.parse().context("--virt")?;
            let gltf = args.path("gltf")?;
            let glb = std::fs::read(&gltf).with_context(|| format!("reading {}", gltf.display()))?;
            let mut moved = if geometry_edit::same_mesh(&bytes, virt, &glb)? {
                let mut d = bytes.clone();
                // a vertex the glTF has no more: its UVs were changed, which only a new mesh can hold
                geometry_edit::import(&mut d, virt, &glb).ok().filter(|r| r.lost == 0).map(|r| (d, r))
            } else {
                None
            };
            if let Some((d, _)) = &mut moved {
                geometry_edit::keep_shape(d, virt, &bytes)?;
            }
            let (out_bytes, report, rebuilt) = match moved {
                Some((d, r)) => (d, serde_json::to_value(r)?, false),
                None => {
                    let mut d = bytes.clone();
                    let r = geometry_edit::replace_all(&mut d, virt, &glb)?;
                    geometry_edit::keep_shape(&mut d, virt, &bytes)?;
                    (mesh_store::finish(d, virt, bytes.len()), serde_json::to_value(r)?, true)
                }
            };
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &out_bytes)?;
            json!({ "out": out, "bytes": out_bytes.len(), "rebuilt": rebuilt, "report": report })
        }

        // UVs alone, in place; `--before` is the glTF the edited one was made from.
        "model-uv" => {
            let input = PathBuf::from(args.word(0, "in")?);
            let mut bytes = std::fs::read(&input).with_context(|| format!("reading {}", input.display()))?;
            let virt: usize = args.opt("virt")?.parse().context("--virt")?;
            // a converted car's file isn't laid out as the game's is
            let virt = mesh_store::virt_of(&bytes, virt);
            let read = |name: &str| args.path(name).and_then(|p| std::fs::read(&p).with_context(|| format!("reading {}", p.display())));
            let report = geometry_edit::set_uvs(&mut bytes, virt, &read("before")?, &read("gltf")?)?;
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &bytes)?;
            json!({ "out": out, "bytes": bytes.len(), "report": report })
        }

        // vicerpf's glTF of an entry with the UVs an edited copy of the entry has.
        "model-uv-read" => {
            let input = PathBuf::from(args.word(0, "in")?);
            let bytes = std::fs::read(&input).with_context(|| format!("reading {}", input.display()))?;
            let virt: usize = args.opt("virt")?.parse().context("--virt")?;
            let virt = mesh_store::virt_of(&bytes, virt);
            let before = args.path("before")?;
            let glb = std::fs::read(&before).with_context(|| format!("reading {}", before.display()))?;
            let (glb, changed, pieces) = geometry_edit::read_uvs(&bytes, virt, &glb)?;
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &glb)?;
            json!({ "out": out, "changed": changed, "pieces": pieces })
        }

        // A model of the user's own for the map (map.rs `own_model`).
        "map-own" => {
            let names = args.opts.get("names").map(PathBuf::from);
            let instead = args.opts.get("as").map(String::as_str);
            // --texture <hash> --size <w>x<h> --picture <png>: the glb's look goes into that texture of a store
            let picture = match args.opts.get("texture") {
                Some(hash) => {
                    let (w, h) = args.opt("size")?.split_once('x').context("--size is <width>x<height>")?;
                    Some(map::Picture { hash: u64::from_str_radix(hash, 16).context("--texture is 16 hex digits")?, width: w.parse().context("--size")?, height: h.parse().context("--size")?, out: args.path("picture")? })
                }
                None => None,
            };
            // --material <n|none>: only that material's meshes (a piece of the model; --part <n>: which, when they are
            // split into several), --cutout keeping its picture's alpha; --collision: the piece that only carries the model's collision
            let piece = match args.opts.get("material") {
                _ if args.flag("collision") => {
                    // --box <six numbers>: what of the model it makes solid, its low corner and its high one
                    let solid = args.opts.get("box").map(|b| -> Result<_> {
                        let v: Vec<f32> = b.split(',').map(str::parse).collect::<std::result::Result<_, _>>().context("--box takes six numbers")?;
                        let v: [f32; 6] = v.try_into().map_err(|_| anyhow::anyhow!("--box takes six numbers"))?;
                        Ok(([v[0], v[1], v[2]], [v[3], v[4], v[5]]))
                    });
                    Some(map::Piece { material: None, part: 0, joined: false, cutout: false, collision: true, solid: solid.transpose()? })
                }
                Some(m) => Some(map::Piece {
                    material: if m == "none" { None } else { Some(m.parse().context("--material is a number or none")?) },
                    part: args.opts.get("part").map_or(Ok(0), |v| v.parse()).context("--part")?,
                    joined: args.flag("joined"),
                    cutout: args.flag("cutout"),
                    collision: false,
                    solid: None,
                }),
                None => None,
            };
            // --kind <plain|bumpy|glass|glow>, --bumps <hash>=<dds> and --shine <hash>=<dds>: how the material looks beyond its colours
            let sheet = |name: &str| -> Result<Option<map::look::Sheet>> {
                args.opts.get(name).map(|v| {
                    let (hash, out) = v.split_once('=').with_context(|| format!("--{name} is <hash>=<file>"))?;
                    Ok(map::look::Sheet { hash: u64::from_str_radix(hash, 16).with_context(|| format!("--{name} starts with 16 hex digits"))?, out: PathBuf::from(out) })
                }).transpose()
            };
            let look = map::look::Look { kind: map::look::Kind::named(args.opts.get("kind").map(String::as_str))?, bumps: sheet("bumps")?, shine: sheet("shine")? };
            let look = Some(look).filter(|l| l.kind != map::look::Kind::Plain || l.bumps.is_some() || l.shine.is_some());
            map::own_model(&args.path("game")?, names, &args.path("gltf")?, args.opt("name")?, args.opt("carrier")?, &args.path("out")?, instead, picture.as_ref(), piece.as_ref(), look.as_ref())?
        }

        // A .glb of several objects taken apart: each different mesh a .glb in --out, and where each object stands.
        "map-scene" => map::scene::apart(&args.path("gltf")?, &args.path("out")?)?,

        // The pieces an own model is built in: the collision (--solid none|box|boxes), then one a material.
        "map-own-pieces" => map::own_pieces(&args.path("gltf")?, map::Solid::named(args.opts.get("solid").map(String::as_str))?)?,

        // A rim or tyre of a glTF in the place of one of the game's wheel models (wheel.rs).
        "wheel-build" => {
            let names = args.opts.get("names").map(PathBuf::from);
            let face = match args.opts.get("face").map(String::as_str) {
                None => None,
                Some("high") => Some(true),
                Some("low") => Some(false),
                Some(other) => bail!("--face is low or high, not {other}"),
            };
            let colours = match args.opts.get("paints") {
                None => None,
                Some(list) => {
                    let n: Vec<u8> = list.split(',').map(str::parse).collect::<std::result::Result<_, _>>().context("--paints takes three numbers")?;
                    Some(<[u8; 3]>::try_from(n).map_err(|_| anyhow::anyhow!("--paints takes three numbers"))?)
                }
            };
            wheel::build(&args.path("game")?, names, &args.path("model")?, args.opt("as")?, args.flag("tyre"), args.flag("flip"), face, args.opts.get("mesh").map(String::as_str), colours, &args.path("out")?)?
        }

        // Props of an archive that no map places, which an own model can take the place of (see map-own --as).
        "map-donors" => {
            let names = args.opts.get("names").map(PathBuf::from);
            map::donors(&args.path("game")?, &args.path("work")?, names, args.opt("archive")?)?
        }

        // A glTF of any topology (vicerpf's glTF of this entry, remodelled) put into the entry's own buffers.
        "model-replace" => {
            let input = PathBuf::from(args.word(0, "in")?);
            let mut bytes = std::fs::read(&input).with_context(|| format!("reading {}", input.display()))?;
            let virt: usize = args.opt("virt")?.parse().context("--virt")?;
            let gltf = args.path("gltf")?;
            let glb = std::fs::read(&gltf).with_context(|| format!("reading {}", gltf.display()))?;
            let before = bytes.clone();
            let lod: usize = args.opts.get("lod").map_or(Ok(0), |v| v.parse()).context("--lod")?;
            ensure!(lod < 4, "--lod is 0 (high) to 3");
            let report = geometry_edit::replace(&mut bytes, virt, &glb, lod, args.flag("clear"))?;
            geometry_edit::keep_shape(&mut bytes, virt, &before)?;
            let bytes = mesh_store::finish(bytes, virt, before.len());
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, &bytes)?;
            json!({ "out": out, "bytes": bytes.len(), "report": report })
        }

        // Every geometry read, written back and read again, in place and grown: what comes back must be what went in.
        "mesh-check" => {
            let input = PathBuf::from(args.word(0, "in")?);
            let (bytes, tag) = mesh_store::open(std::fs::read(&input).with_context(|| format!("reading {}", input.display()))?);
            let virt: usize = args.opts.get("virt").map(|v| v.parse()).transpose().context("--virt")?.or(tag).context("missing --virt")?;
            mesh_store::check(&bytes, virt)?
        }

        // A Forza Horizon car's zip as a glTF (forza.rs).
        "forza-car" => forza::car(Path::new(args.word(0, "car.zip")?), args.opts.get("stock").map(Path::new), &args.path("out")?, args.flag("keep-side"), args.flag("lamps-shut"))?,
        // GTA V add-on cars (fivem.rs): the ones in a folder or the one in a file, and one as a glTF
        "fivem-cars" => fivem::cars(Path::new(args.word(0, "folder or car.yft")?))?,
        "fivem-car" => {
            let livery = args.opts.get("livery").map(|v| v.parse()).transpose().context("--livery")?;
            fivem::car(Path::new(args.word(0, "car.yft")?), livery, &args.path("out")?)?
        }
        // Need for Speed Unbound cars (nfs.rs): the ones in a pack of exported models, and one as a glTF
        "nfs-cars" => nfs::cars(Path::new(args.word(0, "pack.zip")?))?,
        "nfs-car" => nfs::car(Path::new(args.word(0, "pack.zip")?), args.word(1, "car")?, &args.path("out")?)?,
        // What a Forza car's zip holds of parts and upgrades, for studying: a line of JSON a car (forza_parts.rs).
        "forza-inventory" => {
            let mut out = std::io::BufWriter::new(std::fs::File::create(args.path("out")?)?);
            for zip in &args.words {
                let one = forza_parts::inventory(Path::new(zip)).unwrap_or_else(|e| json!({ "file": zip, "problem": format!("{e:#}") }));
                std::io::Write::write_all(&mut out, format!("{one}\n").as_bytes())?;
            }
            json!({ "cars": args.words.len() })
        }
        // The sizes and checksums of the game's own cars (src/forza_stock.bin), which tell a modified one.
        "forza-baseline" => {
            let b = forza_parts::baseline(&args.words)?;
            std::fs::write(args.path("out")?, &b)?;
            json!({ "cars": args.words.len(), "bytes": b.len() })
        }
        // Each modified car against the game's own of its name in --stock <folder>.
        "forza-survey" => {
            use rayon::prelude::*;
            let stock = args.path("stock")?;
            let rows: Vec<String> = args.words.par_iter()
                .map(|zip| {
                    let zip = Path::new(zip);
                    forza_parts::survey(zip, &stock.join(zip.file_name().unwrap_or_default())).unwrap_or_else(|e| json!({ "file": zip, "problem": format!("{e:#}") })).to_string()
                })
                .collect();
            std::fs::write(args.path("out")?, rows.join("\n"))?;
            json!({ "cars": rows.len() })
        }
        // The engine of a Forza car (forza_sound.rs): what it is heard with, and the changes that give it to a game car.
        "forza-engine" => forza_sound::look(Path::new(args.word(0, "car.zip")?), args.opts.get("packs").map(Path::new), args.opts.get("stock").map(Path::new), args.opts.get("beside").map(Path::new), args.flag("original"))?,
        "forza-engine-plan" => {
            let ctx = Ctx::from(&args)?;
            let names = args.opts.get("names").map(PathBuf::from);
            let taken = args.opts.get("taken").map(|t| t.split(',').map(str::to_owned).collect()).unwrap_or_default();
            let pack = |n: &str| args.opts.get(n).map(Path::new);
            // the exhaust at Forza's Stock, Street, Sport and Race, `|` between them (an empty one: none)
            let levels: Vec<Option<&Path>> = args.opts.get("exhaust-levels").map(|l| l.split('|').map(|p| (!p.is_empty()).then(|| Path::new(p))).collect()).unwrap_or_default();
            let scale = args.opts.get("scale").map(|s| s.parse::<f32>()).transpose().context("--scale")?;
            let mut how = forza_sound::How::new(pack("intake").map(Path::to_path_buf), scale, pack("valve").map(Path::to_path_buf), pack("packs"), pack("stock"), args.flag("original"));
            how.cams = args.opts.get("cams").map(|c| c.parse::<f32>()).transpose().context("--cams")?.unwrap_or(0.0);
            forza_sound::plan(&ctx.game, names, &ctx.index_dir(), args.opt("donor")?, pack("engine"), pack("exhaust"), &levels, &how, &taken, args.flag("new-car"), &args.path("out")?)?
        }
        "forza-wheel" => forza::wheel(Path::new(args.word(0, "wheel.zip")?), &args.path("out")?)?,

        // A car model from outside the game, fitted onto a donor and sorted into parts for part-build.
        "car-split" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let opt = car_options(&args)?;
            parts::split_car(&reader, &game, Path::new(args.word(0, "car model")?), args.opt("entry")?, &args.path("donor-glb")?, &opt, &args.path("out")?)?
        }

        // Each material of a car model and the finish the converter gives it (the Car Converter's Materials step).
        "car-materials" => car_convert::materials(Path::new(args.word(0, "car model")?), &car_options(&args)?)?,

        // The game's cars, the ones shaped most like a model first.
        "car-donors" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            json!({ "donors": parts::donors(&reader, &game, Path::new(args.word(0, "car model")?))? })
        }

        // A model of your own for the Map Editor: an OBJ, its materials and pictures as one .glb (obj_glb.rs).
        "obj-glb" => obj_glb::obj_to_glb(Path::new(args.word(0, "file.obj")?), Path::new(args.opt("out")?))?,

        "materials" => {
            let glb = PathBuf::from(args.word(0, "file.glb")?);
            json!({ "materials": ovf::model::material_report(&glb)? })
        }

        "vehicles" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            json!({ "vehicles": vehicle::list(&reader, &game)? })
        }

        "vehicle-paints" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            vehicle::paints(&reader, &game, args.word(0, "name")?)?
        }

        "vehicle-finish" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let input = args.word(0, "file.glb")?;
            let mut glb = std::fs::read(input).with_context(|| format!("reading {input}"))?;
            // --from: a mod's file in place of the game's model; --pictures: the mod, for its own textures
            let (bytes, virt, _) = parts::resource(&reader, &game, args.opt("entry")?, args.opts.get("from").map(Path::new))?;
            if let Some(folder) = args.opts.get("pictures") {
                glb = vehicle::with_pictures(glb, Path::new(folder))?;
            }
            let paint = match args.opts.get("paint") {
                Some(hex) => {
                    ensure!(hex.len() == 6 && hex.is_ascii(), "--paint: RRGGBB");
                    let n = u32::from_str_radix(hex, 16).context("--paint: RRGGBB")?;
                    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
                }
                None => None,
            };
            let rims: Option<vehicle::Rims> = args.opts.get("rims").map(|r| serde_json::from_str(r)).transpose().context("--rims")?;
            let (done, report) = vehicle::finish(&glb, &bytes, virt, paint, rims.as_ref())?;
            let out = args.path("out")?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&out, done)?;
            json!({ "out": out, "report": report })
        }

        // A car's glTF, whole or in pieces, with upgrades on it.
        "vehicle-dress" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let input = args.word(0, "file.glb")?;
            let glb = std::fs::read(input).with_context(|| format!("reading {input}"))?;
            let plan = args.path("plan")?;
            let plan: fitted::Plan = serde_json::from_slice(&std::fs::read(&plan).with_context(|| format!("reading {}", plan.display()))?).context("--plan")?;
            let model = parts::Model::open_from(&reader, &game, args.opt("entry")?, args.opts.get("from").map(Path::new))?.0;
            let (done, report) = fitted::dress(&model, &glb, &plan)?;
            write_out(&args.path("out")?, &done)?;
            report
        }

        // A vehicle in pieces (parts.rs), from its finished glTF.
        "part-scene" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let input = args.word(0, "file.glb")?;
            let glb = std::fs::read(input).with_context(|| format!("reading {input}"))?;
            let (done, report) = parts::scene(&reader, &game, args.opt("entry")?, args.opts.get("from").map(Path::new), &glb, args.opts.get("vehicle").map(String::as_str))?;
            write_out(&args.path("out")?, &done)?;
            report
        }

        // A part from a file or from another vehicle, as a glTF to look at.
        "part-source" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let (done, report) = parts::source_glb(&reader, &game, args.word(0, "file or entry")?, &args.list("bones"))?;
            write_out(&args.path("out")?, &done)?;
            report
        }

        // The backfire (backfire.rs): its rules in the game's vehicle effects, and a mod's own.
        "backfire-info" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            backfire::info(&reader, &game)?
        }
        "backfire-build" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let look: backfire::Look = match args.opts.get("look") {
                Some(text) => serde_json::from_str(text).context("--look: {\"colour\": [r, g, b] or null, \"size\": factor}")?,
                None => backfire::Look::default(),
            };
            backfire::build(&reader, &game, &look, &args.path("out")?)?
        }
        // the pictures the game shines through lamps (hex, comma between), as <name>.beam
        "light-pictures" => backfire::beams(&args.path("game")?, &args.opt("pictures")?.split(',').map(|h| Ok((h.to_owned(), u64::from_str_radix(h, 16).context("--pictures")?))).collect::<Result<Vec<_>>>()?, 512, &args.path("out")?)?,
        "backfire-flame" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            backfire::flame_pictures(&reader, &game, &args.path("out")?)?
        }
        "backfire-try" => {
            let ctx = Ctx::from(&args)?;
            let names = args.opts.get("names").map(PathBuf::from);
            let gain = args.opts.get("gain").map(|g| g.parse::<f32>()).transpose().context("--gain: decibels")?.unwrap_or(backfire::POPS_GAIN);
            let car = args.opts.get("car").map(|c| (c.as_str(), args.opts.get("mod").map(Path::new)));
            backfire::try_pops(
                (&ctx.game, names, &ctx.index_dir()),
                args.opts.get("from").map(Path::new),
                args.opts.get("kind").map_or("both", String::as_str),
                gain,
                car,
                &args.path("out")?,
            )?
        }
        "backfire-forza" => backfire::forza_sounds(&args.path("forza")?, args.opts.get("folder").map(Path::new), backfire::POPS, args.opts.get("bank").map(String::as_str), &args.path("out")?)?,
        // Forza's blow-off valves: the names of them all, or the sounds of one
        "blow-off-forza" => match args.opts.get("bank") {
            Some(bank) => backfire::forza_sounds(&args.path("forza")?, args.opts.get("folder").map(Path::new), backfire::VALVES, Some(bank), &args.path("out")?)?,
            None => json!({ "banks": backfire::forza_banks(&args.path("forza")?, args.opts.get("folder").map(Path::new), backfire::VALVES)?.into_iter().map(|b| b.0).collect::<Vec<_>>() }),
        },
        // Forza's turbos: the kinds of them, or the whistle of one
        "turbo-forza" => forza_sound::turbines(&args.path("cars")?, args.opts.get("packs").map(Path::new), args.flag("original"), args.opts.get("kind").map(String::as_str), args.opts.get("out").map(Path::new))?,
        "backfire-pops" => {
            // the WAV files of a folder (as backfire-forza writes a bank's)
            let files = backfire::wavs(&args.path("from")?)?;
            let kind = args.opts.get("kind").map_or("both", String::as_str);
            // louder than the game's by loudness: Forza's sharp pops sound quieter than the game's deep ones at the same
            let gain = args.opts.get("gain").map(|g| g.parse::<f32>()).transpose().context("--gain: decibels")?.unwrap_or(backfire::POPS_GAIN);
            backfire::pops_plan(&files, kind != "crackles", kind != "bangs", gain)?
        }

        // Liveries (livery.rs): the car's paint in the five views, and a livery printed on the car.
        "livery-guide" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let hide = args.list("hide").iter().map(|b| b.parse::<u32>()).collect::<Result<Vec<_>, _>>().context("--hide: bones by their number")?;
            livery::guide(&reader, &game, args.word(0, "entry")?, args.opts.get("from").map(Path::new), &args.path("car")?, &hide, args.flag("windows"), &args.path("out")?)?
        }
        "livery-compose" => {
            let plan = args.path("plan")?;
            let plan: livery::Plan = serde_json::from_slice(&std::fs::read(&plan).with_context(|| format!("reading {}", plan.display()))?).context("--plan")?;
            livery::preview(&plan, &args.path("over")?, &args.path("out")?, args.opts.get("picture").map(PathBuf::from).as_deref())?
        }
        "livery-template" => livery::template(&args.path("over")?, &args.path("out")?)?,
        "livery-build" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let plan = args.path("plan")?;
            let plan: livery::Plan = serde_json::from_slice(&std::fs::read(&plan).with_context(|| format!("reading {}", plan.display()))?).context("--plan")?;
            livery::build(&reader, &game, &plan, &args.path("out")?)?
        }

        "livery-shop" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let look = args.path("look")?;
            let look: livery::Look = serde_json::from_slice(&std::fs::read(&look).with_context(|| format!("reading {}", look.display()))?).context("--look")?;
            livery::shop(&reader, &game, args.word(0, "entry")?, &look, &args.path("out")?)?
        }

        "livery-wrap" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let plan = args.path("plan")?;
            let plan: livery::Plan = serde_json::from_slice(&std::fs::read(&plan).with_context(|| format!("reading {}", plan.display()))?).context("--plan")?;
            livery::wrap(&reader, &game, &plan, &args.path("picture")?, &args.path("mask")?)?
        }

        // The edits of a plan made in the game's models, written to a mod's folder.
        "part-build" => {
            let game = args.path("game")?;
            let reader = toc::Reader::new(&game, args.opts.get("names").map(PathBuf::from))?;
            let plan = args.path("plan")?;
            let plan: parts::Plan = serde_json::from_slice(&std::fs::read(&plan).with_context(|| format!("reading {}", plan.display()))?).context("--plan")?;
            parts::build(&reader, &game, &plan, &args.path("out")?)?
        }

        "name-hash" => json!({ "hashes": args.words.iter().map(|w| parts::name_hash(w)).collect::<Vec<_>>() }),

        "characters" => {
            let ctx = Ctx::from(&args)?;
            json!({ "characters": ovf::characters::character_list(&ctx.game, &ctx.work, progress)? })
        }

        "face-skins" => {
            let ctx = Ctx::from(&args)?;
            ctx.ensure_scanned(ovf::characters::CHARACTER_PARTS)?;
            skin::faces(&ctx.game, &ctx.work, args.word(0, "name")?)?
        }

        "character-parts" => {
            let ctx = Ctx::from(&args)?;
            ctx.ensure_scanned(ovf::characters::CHARACTER_PARTS)?;
            serde_json::to_value(people::parts(&ctx.game, &ctx.work, args.word(0, "name")?)?)?
        }

        "character-glb" => {
            let ctx = Ctx::from(&args)?;
            let parts: Option<Vec<u64>> = args
                .opts
                .get("parts")
                .map(|list| list.split(',').filter(|s| !s.is_empty()).map(parse_u64).collect())
                .transpose()?;
            ctx.ensure_scanned(ovf::characters::CHARACTER_PARTS)?;
            for archive in people::COLOURS {
                // without it some colours are missing, no more
                if let Err(error) = ctx.ensure_scanned(archive) {
                    eprintln!("{archive}: {error:#}");
                }
            }
            let outfit = args.opts.get("outfit").map_or(Ok(0), |v| v.parse()).context("--outfit")?;
            let glb = people::glb(&ctx.game, &ctx.work, args.word(0, "name")?, parts.as_deref(), outfit, !args.flag("no-hair"))?;
            json!({ "glb": glb })
        }

        // The Animation Editor's (anim.rs).
        "anim-file" => {
            let m = motion::read(Path::new(args.word(0, "file")?), args.opts.get("animation").map(String::as_str))?;
            json!({
                "animations": m.animations.iter().map(|(n, s)| json!({ "name": n, "seconds": s })).collect::<Vec<_>>(),
                "bones": m.nodes.iter().map(|n| &n.name).collect::<Vec<_>>(),
            })
        }
        "anim-dicts" | "anim-clips" | "anim-glb" | "anim-build" => {
            let ctx = Ctx::from(&args)?;
            ctx.ensure_scanned(anim::ARCHIVE)?;
            if args.opts.contains_key("plan") {
                // the game's skeleton, for a movement from another one
                ctx.ensure_scanned(ovf::characters::CHARACTER_PARTS)?;
                sixng_core::names::set_work_dir(&ctx.work);
            }
            let plan = || -> Result<anim::Plan> {
                let at = args.path("plan")?;
                serde_json::from_slice(&std::fs::read(&at).with_context(|| format!("reading {}", at.display()))?).context("--plan")
            };
            match command.as_str() {
                "anim-dicts" => {
                    let limit = args.opts.get("limit").map_or(Ok(500), |v| v.parse()).context("--limit")?;
                    anim::dictionaries(&ctx.game, &ctx.work, args.opts.get("find").map_or("", String::as_str), limit)?
                }
                "anim-clips" => anim::clips(&anim::Dict::load(&ctx.game, &ctx.work, args.word(0, "dictionary")?)?),
                "anim-glb" => {
                    let d = anim::Dict::load(&ctx.game, &ctx.work, args.word(0, "dictionary")?)?;
                    let clip = args.word(1, "clip")?;
                    let (parsed, report) = if args.opts.contains_key("plan") {
                        let p = plan()?;
                        let d = anim::with_new_clips(d, &p.clips)?;
                        let (bytes, report) = anim::apply(&ctx.game, &d, &p.clips)?;
                        (anim::Dict::from_bytes(&d.id, bytes)?.parsed, json!(report))
                    } else {
                        (d.parsed, json!(null))
                    };
                    let character = args.opt("character")?;
                    ctx.ensure_scanned(ovf::characters::CHARACTER_PARTS)?;
                    for archive in people::COLOURS {
                        if let Err(error) = ctx.ensure_scanned(archive) {
                            eprintln!("{archive}: {error:#}");
                        }
                    }
                    let outfit = args.opts.get("outfit").map_or(Ok(0), |v| v.parse()).context("--outfit")?;
                    let glb = people::glb(&ctx.game, &ctx.work, character, None, outfit, !args.flag("no-hair"))?;
                    let mut r = anim::add_animation(&glb, &parsed, clip, args.flag("root-motion"), &args.path("out")?)?;
                    r["edits"] = report;
                    r
                }
                _ => anim::build(&ctx.game, &ctx.work, args.opts.get("names").map(PathBuf::from), &plan()?, &args.path("out")?)?,
            }
        }

        // GTA V clothes in a folder (fivem/clothes.rs)
        "fivem-clothes" => fivem::clothes::list(Path::new(args.word(0, "folder")?))?,

        // Clothes from outside the game (garment.rs): what is in a file, which of the game's can be replaced, and the
        // new one, as a picture and as files for a mod.
        "garment-parts" => garment::parts_of(Path::new(args.word(0, "file")?))?,
        "garment-places" | "garment-build" | "garment-pictures" => {
            let ctx = Ctx::from(&args)?;
            let names = args.opts.get("names").map(PathBuf::from);
            ctx.ensure_scanned(ovf::characters::CHARACTER_PARTS)?;
            if command == "garment-places" {
                garment::places_for(&ctx.game, &ctx.work, names, args.opt("fit")?)?
            } else if command == "garment-pictures" {
                garment::small_pictures(&ctx.game, &ctx.work, names, &args.path("plan")?)?
            } else {
                let at = args.path("plan")?;
                let plan = serde_json::from_slice(&std::fs::read(&at).with_context(|| format!("reading {}", at.display()))?).context("--plan")?;
                let path = |name: &str| args.opts.get(name).map(PathBuf::from);
                garment::build(&ctx.game, &ctx.work, names, &plan, path("preview").as_deref(), path("out").as_deref(), path("layout").as_deref(), path("prints").as_deref())?
            }
        }

        // The Outfit Editor's (wear.rs).
        "outfit-characters" | "outfit-wardrobe" | "outfit-closet" | "outfit-palettes" | "outfit-look" | "outfit-build" | "outfit-check" => {
            let ctx = Ctx::from(&args)?;
            let names = args.opts.get("names").map(PathBuf::from);
            ctx.ensure_scanned(ovf::characters::CHARACTER_PARTS)?;
            if command != "outfit-characters" {
                for archive in people::COLOURS {
                    // without it some colours are missing, no more
                    if let Err(error) = ctx.ensure_scanned(archive) {
                        eprintln!("{archive}: {error:#}");
                    }
                }
            }
            let plan = || -> Result<Vec<u8>> {
                let at = args.path("plan")?;
                std::fs::read(&at).with_context(|| format!("reading {}", at.display()))
            };
            match command.as_str() {
                "outfit-characters" => wear::characters(&ctx.game, &ctx.work, names)?,
                "outfit-wardrobe" => wear::wardrobe(&ctx.game, &ctx.work, names, args.word(0, "character")?)?,
                "outfit-closet" => wear::closet(&ctx.game, &ctx.work, names, args.opt("fit")?)?,
                "outfit-palettes" => json!({ "palettes": ovf::outfits::palettes(&ctx.game, &ctx.work)? }),
                "outfit-look" => json!({ "glb": wear::picture(&ctx.game, &ctx.work, names, &serde_json::from_slice(&plan()?).context("--plan")?)? }),
                "outfit-build" => wear::build(&ctx.game, &ctx.work, names, &serde_json::from_slice(&plan()?).context("--plan")?, &args.path("out")?)?,
                _ => wear::check(&ctx.game, &ctx.work, names)?,
            }
        }

        // The Sound Editor's (sounds.rs).
        "sound-unpack" => sound_files::unpack(&args.path("file")?, &args.path("out")?, args.opts.get("exe").map(Path::new))?,
        "sound-turbo" => sounds::turbo_sound(&args.path("file")?, args.opt("as")? == "flutter", &args.path("out")?)?,
        "sound-look" => sounds::look(&args.path("file")?)?,
        "sound-index" | "sound-wav" | "sound-try" | "sound-build" | "sound-engine" | "sound-set-up" => {
            let ctx = Ctx::from(&args)?;
            let names = args.opts.get("names").map(PathBuf::from);
            let plan = || -> Result<Vec<u8>> {
                let at = args.path("plan")?;
                std::fs::read(&at).with_context(|| format!("reading {}", at.display()))
            };
            match command.as_str() {
                "sound-index" => sounds::index(&ctx.game, names, &ctx.index_dir())?,
                "sound-wav" => sounds::wav(&ctx.game, names, args.opt("bank")?, args.opt("id")?, &args.path("out")?)?,
                "sound-set-up" => sounds::set_up(&ctx.game, names, args.opt("car")?)?,
                "sound-engine" => sounds::engine(&ctx.game, names, &ctx.index_dir(), args.opt("car")?, args.opts.get("level").map_or(Ok(0), |l| l.parse()).context("--level (0 to 3)")?, args.opts.get("mod").map(Path::new), &args.path("out")?)?,
                "sound-try" => sounds::attempt(&ctx.game, names, &serde_json::from_slice(&plan()?).context("--plan")?, &args.path("out")?)?,
                _ => sounds::build(&ctx.game, names, &serde_json::from_slice(&plan()?).context("--plan")?, &args.path("out")?)?,
            }
        }

        other => bail!("unknown command {other}"),
    })
}

/// The car converter's options: `--fit`, `--yaw` (quarter turns) and `--finishes` (a JSON object, material name to
/// finish).
fn car_options(args: &Args) -> Result<car_convert::Options> {
    Ok(car_convert::Options {
        fit: args.opts.get("fit").map(|s| s.parse()).transpose()?,
        yaw: args.opts.get("yaw").map(|s| s.parse()).transpose().context("--yaw (quarter turns, 0 to 3)")?,
        finishes: args.opts.get("finishes").map(|s| serde_json::from_str(s)).transpose().context("--finishes: a JSON object, material name to finish")?.unwrap_or_default(),
        plain: args.opts.get("textures").is_some_and(|s| s == "off"),
    })
}
