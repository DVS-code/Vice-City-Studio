//! The other direction of `convert`: files as `convert` writes them, edited, back into the entry they
//! came from. The original entry is the template, so what a converted form leaves out (layout,
//! padding, values not shown) stays as it was, and an unedited file gives the entry's own bytes.
//!
//! - `<entry>.json` (text table): texts by label, `texttable::apply`.
//! - `<entry>.vcsadd` (Vice City Studio, the vehicle index, class manifests and handling): add-on vehicles, `addon::apply`; of a data
//!   resource: what it changes of the items it names, `pso::items::apply`. For
//!   any other file: some of its u32s by where they are, `words`.
//! - `<entry>.xml` (PSIN data, or a PSO resource that is not a text table): values, written in place,
//!   `pso::apply`.
//! - `<entry>.xml` (RBF0 data): the file written again from the XML, `rbf::apply`.
//! - `<entry>/<texture>.png` (texture dictionary): the texture's pixels, every mip level made from
//!   the image and encoded in the texture's own format and tiling, `texture::replace`. The image must
//!   have the texture's size. `<entry>/<texture>.dds`: its levels' bytes as they are, in the texture's
//!   own format and size, `texture::replace_dds`.
//! - `<entry>.opus`, or `<entry>/<index>_<hash>.opus` when it has more than one (AWC audio): a sound's
//!   Opus packets, `awc::import`; for a music stream, one file per channel replaced. `.wav` the same
//!   way for a PCM sound's samples.

use crate::{awc, texttable, texture};
use anyhow::{bail, ensure, Context, Result};
use std::path::{Path, PathBuf};
use vicerpf_core::platform::Platform;
use vicerpf_core::plugin::Converter;

/// The extensions of the converted forms that stand for a whole entry (`<entry>.<ext>`). `ogg` is none:
/// it is here so that such a file is refused with what to do, not added as a new entry.
pub const WHOLE: &[&str] = &["json", "opus", "wav", "xml", "ogg", crate::addon::EXT];

/// The extensions of converted forms, taken in any letter case (`.PNG` is `.png`).
const FORMS: &[&str] = &["json", "opus", "wav", "xml", "ogg", "png", "dds", crate::addon::EXT];

/// A text file a modder saved, as UTF-8: a leading byte order mark (Notepad and PowerShell write one) is
/// skipped; UTF-16 and other encodings are refused with what to do.
fn utf8(b: &[u8], p: &Path) -> Result<String> {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    // UTF-16 has a NUL beside every ASCII character, and text has none
    let utf16 = b.starts_with(b"\xFF\xFE") || b.starts_with(b"\xFE\xFF") || b.contains(&0);
    match std::str::from_utf8(b) {
        Ok(s) if !utf16 => Ok(s.to_string()),
        _ => bail!("{} is {}: save it as UTF-8", p.display(), if utf16 { "UTF-16 (Unicode)" } else { "not UTF-8 (another encoding)" }),
    }
}

/// `{"words": [[offset, the game's u32 there, the new one], ...]}` put into `out`. `data` is the game's own: when a word
/// isn't what it was, the game has another version of the file, and nothing in it is where it was.
fn words(data: &[u8], out: &mut [u8], text: &str) -> Result<()> {
    let v: serde_json::Value = serde_json::from_str(text)?;
    let list = v.get("words").and_then(|w| w.as_array()).context("no list of words")?;
    for w in list {
        let n = |i: usize| w.get(i).and_then(|x| x.as_u64()).and_then(|x| u32::try_from(x).ok()).context("a word is [offset, was, now]");
        let (at, was, now) = (n(0)? as usize, n(1)?, n(2)?);
        let there = data.get(at..at + 4).context("a word past the end of the file")?;
        ensure!(there == was.to_le_bytes(), "made for another version of the game: save the mod again in Vice City Studio");
        out[at..at + 4].copy_from_slice(&now.to_le_bytes());
    }
    Ok(())
}

/// `data` (the entry `name`, `virt` bytes of virtual block) rebuilt from `files`: (the file's path
/// under the entry's folder, or `.<ext>` for `<entry>.<ext>`, and where it is).
pub fn entry(plugins: &[Box<dyn Converter>], platform: &'static Platform, data: &[u8], name: &str, virt: u64, files: &[(String, PathBuf)]) -> Result<Vec<u8>> {
    let read = |p: &PathBuf| std::fs::read(p).with_context(|| format!("reading {}", p.display()));
    // a plugin that makes this extension of this entry, and converts back
    if let [(m, p)] = files {
        if let Some(pl) = plugins.iter().find(|pl| m.strip_prefix('.') == Some(pl.ext()) && pl.handles(name, data)) {
            if let Some(r) = pl.back(name, data, &read(p)?) {
                return r;
            }
            bail!("{name}: plugin {} does not convert back", pl.name());
        }
    }
    let lower = |m: &String| match m.rsplit_once('.') {
        Some((stem, ext)) if FORMS.contains(&ext.to_ascii_lowercase().as_str()) => format!("{stem}.{}", ext.to_ascii_lowercase()),
        _ => m.clone(),
    };
    let files: Vec<(String, PathBuf)> = files.iter().map(|(m, p)| (lower(m), p.clone())).collect();
    // `{"words": ...}` is the other form a `.vcsadd` has
    let worded = |(m, p): &(String, PathBuf)| m == ".vcsadd" && read(p).is_ok_and(|b| b.windows(7).any(|w| w == b"\"words\""));
    if data.starts_with(b"PSIN") && files.iter().any(worded) {
        // a file with other mods' changes in it too (the game's settings: a pool made larger, and an XML): theirs first
        let (words_of, others): (Vec<_>, Vec<_>) = files.into_iter().partition(worded);
        let mut out = if others.is_empty() { data.to_vec() } else { entry(plugins, platform, data, name, virt, &others)? };
        ensure!(out.len() == data.len(), "{name}: mods that add to it and mods that change its numbers can't be put together");
        for (_, p) in &words_of {
            words(data, &mut out, &utf8(&read(p)?, p)?).with_context(|| format!("{name}: {}", p.display()))?;
        }
        return Ok(out);
    }
    let resource = data.get(0x10..0x14) == Some(b"0DRP") && !data.starts_with(b"PSIN") && !files.iter().any(worded);
    match &files[..] {
        // the changes to a data resource, its XML's and those that name what they change, put straight into it, several mods'
        // put together (Vice City Studio); map and type files, whose mods add objects, go the longer way below
        _ if resource && files.iter().all(|f| f.0 == ".vcsadd" || f.0 == ".xml") => {
            // of one mod the XML first: what it names comes on top
            let mut files: Vec<&(String, PathBuf)> = files.iter().collect();
            for i in 1..files.len() {
                if files[i].0 == ".xml" && files[i - 1].0 == ".vcsadd" && files[i].1.parent() == files[i - 1].1.parent() {
                    files.swap(i - 1, i);
                }
            }
            let mut all = files.iter().map(|(m, p)| Ok((p.display().to_string(), m == ".xml", utf8(&read(p)?, p)?))).collect::<Result<Vec<_>>>()?;
            let maps = ["map", "typ"].iter().any(|x| name.to_ascii_lowercase().ends_with(&platform.ext(x)));
            if !(maps && all.iter().any(|f| f.1)) {
                if let Some(out) = crate::pso::items::apply(data, virt, &all)? {
                    return Ok(out);
                }
            }
            // an XML that does more: the XMLs first, the others' changes into what they make
            let xmls: Vec<(String, String)> = all.iter().filter(|f| f.1).map(|f| (f.0.clone(), f.2.clone())).collect();
            all.retain(|f| !f.1);
            let out = match &xmls[..] {
                [one] => crate::pso::apply(data, virt, &one.1)?,
                _ => crate::pso::apply(data, virt, &crate::pso::merge(data, virt, &xmls, maps)?)?,
            };
            if all.is_empty() {
                return Ok(out);
            }
            let grown = out.len() as u64 - (data.len() as u64 - virt);
            crate::pso::items::apply(&out, grown, &all)?.context("no changes were read")
        }
        // several (one per mod): what each changed is put together (Vice City Studio)
        [_, _, ..] if files.iter().all(|f| f.0 == ".xml") && (data.starts_with(b"PSIN") || texttable::is_table(data)) => {
            let all = files.iter().map(|(_, p)| Ok((p.display().to_string(), utf8(&read(p)?, p)?))).collect::<Result<Vec<_>>>()?;
            let lists = ["map", "typ"].iter().any(|x| name.to_ascii_lowercase().ends_with(&platform.ext(x)));
            crate::pso::apply(data, virt, &crate::pso::merge(data, virt, &all, lists)?)
        }
        // RBF files are written whole from one
        _ if files.iter().filter(|f| f.0 == ".xml").count() > 1 => bail!("{name}: more than one .xml file for this entry ({}); only one can be applied", files.iter().map(|f| f.1.display().to_string()).collect::<Vec<_>>().join(", ")),
        // several (one per mod): applied in order, each changing only the texts it differs from the game in
        _ if files.iter().all(|f| f.0 == ".json") && texttable::is_table(data) => {
            let mut edits = Vec::new();
            for (_, p) in &files {
                edits.extend(texttable::from_json(utf8(&read(p)?, p)?.as_bytes()).with_context(|| format!("reading {}", p.display()))?);
            }
            texttable::apply(data, &edits)
        }
        // add-on vehicles' additions to the vehicle index and the class manifests (Vice City Studio): several (one per
        // mod) applied in order
        _ if files.iter().all(|f| f.0 == ".vcsadd") && data.starts_with(b"PSIN") => {
            let adds = files.iter().map(|(_, p)| Ok((utf8(&read(p)?, p)?, p.clone()))).collect::<Result<Vec<_>>>()?;
            crate::addon::apply(data, data, &adds)
        }
        // the same with XMLs that change the game's numbers (a tuned car's handling beside an add-on's own): those first
        _ if data.starts_with(b"PSIN") && files.iter().all(|f| f.0 == ".vcsadd" || f.0 == ".xml") && files.iter().any(|f| f.0 == ".vcsadd") => {
            let (xmls, adds): (Vec<_>, Vec<_>) = files.iter().partition(|f| f.0 == ".xml");
            let xmls = xmls.iter().map(|(_, p)| Ok((p.display().to_string(), utf8(&read(p)?, p)?))).collect::<Result<Vec<_>>>()?;
            let adds = adds.iter().map(|(_, p)| Ok((utf8(&read(p)?, p)?, p.clone()))).collect::<Result<Vec<_>>>()?;
            let changed = match &xmls[..] {
                [one] => crate::pso::apply(data, virt, &one.1)?,
                _ => crate::pso::apply(data, virt, &crate::pso::merge(data, virt, &xmls, false)?)?,
            };
            crate::addon::apply(data, &changed, &adds)
        }
        // the rows of a table that mods change (Vice City Studio, which car sounds how): several (one per mod) applied in order
        _ if files.iter().all(|f| f.0 == ".vcsadd") => {
            let mut out = data.to_vec();
            for (_, p) in &files {
                words(data, &mut out, &utf8(&read(p)?, p)?).with_context(|| format!("{name}: {}", p.display()))?;
            }
            Ok(out)
        }
        [(m, p)] if m == ".xml" && (data.starts_with(b"PSIN") || texttable::is_table(data)) => {
            let xml = utf8(&read(p)?, p)?;
            crate::pso::apply(data, virt, &xml)
        }
        [(m, p)] if m == ".xml" && data.starts_with(crate::rbf::MAGIC) => {
            let xml = utf8(&read(p)?, p)?;
            crate::rbf::apply(&xml).with_context(|| name.to_string())
        }
        _ if name.ends_with(&platform.ext("td")) && virt > 0 => {
            // a PNG and a DDS of one texture in one folder: neither would be seen to win (in two mods' folders the later does)
            let stem = |m: &str| m.rsplit_once('.').map_or(m.to_string(), |x| x.0.to_string());
            if let Some((a, b)) = (0..files.len()).flat_map(|b| (0..b).map(move |a| (a, b))).find(|&(a, b)| stem(&files[a].0) == stem(&files[b].0) && files[a].1.parent() == files[b].1.parent()) {
                bail!("{name}: two files for texture {} ({}, {}); only one can be applied", stem(&files[a].0), files[a].1.display(), files[b].1.display());
            }
            let texs = texture::dictionary(platform, data, virt as usize)?;
            let mut out = data.to_vec();
            for (m, p) in &files {
                let stem = m.strip_suffix(".png").or(m.strip_suffix(".dds")).with_context(|| format!("{}: a texture is replaced by a .png or a .dds file named after it", p.display()))?;
                let Some(t) = texs.iter().find(|t| crate::safe(&t.name) == stem) else {
                    match texs.iter().find(|t| crate::safe(&t.name).eq_ignore_ascii_case(stem)) {
                        Some(t) => bail!("{name} has no texture {stem}, but has {}: texture names are case sensitive, so name the file {}{}", t.name, crate::safe(&t.name), &m[stem.len()..]),
                        None => bail!("{name} has no texture {stem}"),
                    }
                };
                let file = read(p)?;
                if m.ends_with(".dds") {
                    let levels = texture::read_dds(t, &file).with_context(|| format!("reading {}", p.display()))?;
                    texture::replace_dds(&mut out, t, &levels).with_context(|| format!("{name}/{stem}"))?;
                } else {
                    let img = texture::read_png(&file).with_context(|| format!("reading {}", p.display()))?;
                    texture::replace(&mut out, t, &img).with_context(|| format!("{name}/{stem}"))?;
                }
            }
            ensure!(out.len() == data.len());
            Ok(out)
        }
        _ if data.starts_with(b"ADAT") => {
            // a file that does not read is refused by awc::import
            let hashes = awc::names(data).unwrap_or_default();
            let idx = files
                .iter()
                .map(|(m, p)| {
                    let (stem, ext) = m.rsplit_once('.').unwrap_or((m, ""));
                    ensure!(ext == "opus" || ext == "wav", "{}: a sound is replaced by an Ogg Opus file named .opus, or a .wav{}", p.display(), if ext == "ogg" { ": rename it .opus" } else { "" });
                    if stem.is_empty() {
                        return Ok(0);
                    }
                    let (i, hash) = stem.split_once('_').and_then(|(n, h)| Some((n.parse::<usize>().ok()?, h))).with_context(|| format!("{m}: not a stream file as convert names them (NNN_hash.opus or NNN_hash.wav)"))?;
                    if let Some(ok) = hashes.get(i) {
                        ensure!(u32::from_str_radix(hash, 16).is_ok_and(|h| ok.contains(&h)), "{}: stream {i} is {:08x}, not {hash}: name the file {i:03}_{:08x}.{ext}, as convert does", p.display(), ok[0], ok[0]);
                    }
                    Ok(i)
                })
                .collect::<Result<Vec<usize>>>()?;
            // convert's hash for a stream changed once, so a folder converted again can hold an old and a new name for
            // one stream; in different folders (two installed mods) the later one wins
            let same = |a: usize, b: usize| idx[a] == idx[b] && files[a].1.parent() == files[b].1.parent();
            if let Some((a, b)) = (0..idx.len()).flat_map(|a| (a + 1..idx.len()).map(move |b| (a, b))).find(|&(a, b)| same(a, b)) {
                bail!("{name}: two files for stream {} ({}, {}); only one can be applied", idx[a], files[a].1.display(), files[b].1.display());
            }
            let edits = idx.into_iter().zip(&files).map(|(i, (_, p))| Ok((i, read(p)?))).collect::<Result<Vec<_>>>()?;
            // a refusal names the file: the one that is refused alone
            awc::import(data, &edits).map_err(|err| match edits.iter().zip(&files).find_map(|(e, f)| awc::import(data, std::slice::from_ref(e)).err().map(|x| (x, f))) {
                Some((x, (_, p))) => x.context(p.display().to_string()),
                None => err,
            })
        }
        _ => bail!("{name}: {} is not a converted form of this entry", files.iter().map(|f| f.1.display().to_string()).collect::<Vec<_>>().join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_change_words_of_one_table() {
        let data: Vec<u8> = (1u32..6).flat_map(u32::to_le_bytes).collect();
        let mut out = data.clone();
        words(&data, &mut out, r#"{"words":[[4,2,90]]}"#).unwrap();
        // another mod, of which the later wins where both change one
        words(&data, &mut out, r#"{"words":[[4,2,91],[16,5,92]]}"#).unwrap();
        let now: Vec<u32> = out.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
        assert_eq!(now, [1, 91, 3, 4, 92]);
        for bad in [r#"{"words":[[4,7,90]]}"#, r#"{"words":[[18,5,1]]}"#, r#"{"words":[[4,2]]}"#, "{}"] {
            assert!(words(&data, &mut out, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn words_of_a_psin_file_are_changed_in_place() {
        let mut d = b"PSIN".to_vec();
        d.extend([7u32, 100, 9].iter().flat_map(|w| w.to_le_bytes()));
        let p = std::env::temp_dir().join(format!("vicerpf-words-{}.vcsadd", std::process::id()));
        std::fs::write(&p, r#"{"words": [[8, 100, 4000]]}"#).unwrap();
        // two mods that ask for the same
        let files = vec![(".vcsadd".to_string(), p.clone()), (".vcsadd".to_string(), p.clone())];
        let r = entry(&[], &vicerpf_core::platform::XBOX_SERIES, &d, "gameconfig.zmt", 0, &files);
        let _ = std::fs::remove_file(&p);
        d[8..12].copy_from_slice(&4000u32.to_le_bytes());
        assert_eq!(r.unwrap(), d);
    }

    #[test]
    fn an_rbf_entry_is_written_again_from_its_xml() {
        // RBF0, no version word, the element A with no attributes and nothing in it
        let d = b"RBF0\x00\x00\x01\x00A\x00\x00\x00\x00\x00\x00\xFF\xFF";
        let p = std::env::temp_dir().join(format!("vicerpf-rbf-{}.xml", std::process::id()));
        std::fs::write(&p, "<rbf><A/></rbf>").unwrap();
        let files = vec![(".xml".to_string(), p.clone())];
        let r = entry(&[], &vicerpf_core::platform::XBOX_SERIES, d, "x.zmt", 0, &files);
        std::fs::write(&p, "<rbf><A n=\"int:1\"/></rbf>").unwrap();
        let e = entry(&[], &vicerpf_core::platform::XBOX_SERIES, d, "x.zmt", 0, &files).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(r.unwrap(), d);
        assert_eq!(e.len(), d.len() + 2 + 2 + 1 + 4, "an attribute: token, name length, name, 4 bytes");
    }

    #[test]
    fn a_png_and_a_dds_for_one_texture_in_one_folder_are_refused() {
        let files = vec![("t.png".to_string(), PathBuf::from("m/x.ztd/t.png")), ("t.dds".to_string(), PathBuf::from("m/x.ztd/t.dds"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"", "x.ztd", 16, &files).unwrap_err());
        assert!(err.contains("two files for texture t") && err.contains("t.png") && err.contains("t.dds"), "{err}");
    }

    /// Every `step`th texture dictionary of the package (VICERPF_GAME_DIR; VICERPF_STEP, default 50): each
    /// texture as `convert --dds` writes it (every level), then all of them back the way `mod pack` takes
    /// them (`entry`): the entry's own bytes. A texture of a pixel format with a PNG form other than RGBA8
    /// and R16 also goes in from its PNG over zeros: its level 0 comes back. Prints the dictionaries, the
    /// textures by DXGI format, and the textures that have no DDS, by why.
    #[test]
    #[ignore]
    fn dictionaries_come_back_from_their_dds_files() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let step: usize = std::env::var("VICERPF_STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(50);
        let tmp = std::env::temp_dir().join(format!("vicerpf-ddsback-{}", std::process::id()));
        let (mut seen, mut dicts, mut by, mut left) = (0, Vec::new(), std::collections::BTreeMap::<u32, usize>::new(), std::collections::BTreeMap::<String, usize>::new());
        let mut pngs = std::collections::BTreeMap::<u32, usize>::new();
        for a in ctx.archives(&dir).unwrap() {
            for e in a.entries.iter().filter(|e| e.ty == Some(5) && e.virt > 0) {
                seen += 1;
                if seen % step != 0 {
                    continue;
                }
                let (d, name) = (a.read(&ctx.exe, e).unwrap(), ctx.name(e));
                let folder = tmp.join(dicts.len().to_string());
                std::fs::create_dir_all(&folder).unwrap();
                let mut files = Vec::new();
                for t in texture::dictionary(ctx.exe.platform, &d, e.virt as usize).unwrap() {
                    match texture::levels(&t) {
                        Ok(levels) => {
                            let p = folder.join(format!("{}.dds", crate::safe(&t.name)));
                            std::fs::write(&p, texture::dds(&t, &levels)).unwrap();
                            files.push((format!("{}.dds", crate::safe(&t.name)), p));
                            *by.entry(t.format.dxgi).or_default() += 1;
                            if let (24 | 29 | 34 | 49 | 61 | 65, Ok(png)) = (t.format.dxgi, texture::png(&t, &levels[0])) {
                                let mut zeros = d.clone();
                                zeros[t.at..t.at + t.data.len()].fill(0);
                                let t0 = texture::Texture { data: vec![0; t.data.len()], name: t.name.clone(), ..t };
                                assert!(texture::replace(&mut zeros, &t0, &texture::read_png(&png).unwrap()).unwrap());
                                let back = texture::Texture { data: zeros[t0.at..t0.at + t0.data.len()].to_vec(), ..t0 };
                                assert!(texture::level0(&back).unwrap() == levels[0], "{}/{name}/{}", a.label, back.name);
                                *pngs.entry(back.format.dxgi).or_default() += 1;
                            }
                        }
                        Err(err) => *left.entry(format!("DXGI {}: {err:#}", t.format.dxgi)).or_default() += 1,
                    }
                }
                assert!(entry(&[], ctx.exe.platform, &d, &name, e.virt, &files).unwrap() == d, "{}/{name}", a.label);
                dicts.push(format!("{}/{name} ({} textures)", a.label, files.len()));
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
        println!("{} of {seen} dictionaries came back as their own bytes from {} DDS files:", dicts.len(), by.values().sum::<usize>());
        for x in &dicts {
            println!("  {x}");
        }
        println!("by DXGI format: {by:?}
level 0 back from the PNG: {pngs:?}
without a DDS: {left:#?}");
        assert!(!dicts.is_empty());
    }

    /// A JSON saved with a byte order mark (Notepad, PowerShell) and an upper-case extension is taken;
    /// UTF-16 and another encoding are refused with the file and what to do.
    #[test]
    fn a_json_with_a_byte_order_mark_is_taken() {
        let d = crate::texttable::tests::table();
        let p = std::env::temp_dir().join(format!("vicerpf-bom-{}.json", std::process::id()));
        let run = |bytes: &[u8]| {
            std::fs::write(&p, bytes).unwrap();
            entry(&[], &vicerpf_core::platform::XBOX_SERIES, &d, "t", 0, &[(".JSON".to_string(), p.clone())]).map_err(|e| format!("{e:#}"))
        };
        let want = crate::texttable::apply(&d, &[(0x7C40_7083, "Money".into())]).unwrap();
        assert_eq!(run(b"\xEF\xBB\xBF{\r\n  \"0x7C407083\": \"Money\"\r\n}\r\n").unwrap(), want);
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("{\"0x7C407083\": \"Money\"}".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let err = run(&utf16).unwrap_err();
        assert!(err.contains(&p.display().to_string()) && err.contains("is UTF-16 (Unicode): save it as UTF-8"), "{err}");
        assert!(run(b"{\"0x7C407083\": \"Tom\xE1s\"}").unwrap_err().contains("is not UTF-8 (another encoding): save it as UTF-8"));
        let _ = std::fs::remove_file(&p);
    }

    /// A texture named in another letter case than the dictionary's says so, with the name to give.
    #[test]
    fn a_texture_name_in_another_letter_case_is_named() {
        const VIRT: usize = 0x200;
        let mut d = vec![0u8; VIRT + 0x1000];
        let mut put = |o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        let v = |o: u64| (0x5000_0000 + o).to_le_bytes();
        put(0x20, &v(0x40)); // hashes, count, texture pointers, count
        put(0x28, &1u16.to_le_bytes());
        put(0x30, &v(0x50));
        put(0x38, &1u16.to_le_bytes());
        put(0x50, &v(0x60));
        put(0x68, &1024u32.to_le_bytes()); // 32x32 RGBA8
        put(0x6C, &4u16.to_le_bytes());
        put(0x78, &0x6000_0000u64.to_le_bytes());
        put(0x90, &v(0x120)); // the name, 8 bytes in
        put(0x128, b"Busy\0");
        put(0x98, &[32, 0, 32, 0, 1, 0]);
        put(0x9F, &[28, 5, 0, 1]);
        let files = vec![("busy.PNG".to_string(), PathBuf::from("m/x.ztd/busy.PNG"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, &d, "x.ztd", VIRT as u64, &files).unwrap_err());
        assert!(err.contains("x.ztd has no texture busy, but has Busy: texture names are case sensitive, so name the file Busy.png"), "{err}");
    }

    #[test]
    fn two_xml_files_for_one_rbf_entry_are_refused() {
        let files = vec![(".xml".to_string(), PathBuf::from("a/x.xml")), (".xml".to_string(), PathBuf::from("b/x.xml"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"RBF0", "x.pso", 0, &files).unwrap_err());
        assert!(err.contains("more than one .xml") && err.contains("a/x.xml") && err.contains("b/x.xml"), "{err}");
    }

    /// Several .xml files put into one entry of the game: VICERPF_GAME_DIR, VICERPF_ENTRY (its path in the game),
    /// VICERPF_XMLS (the files, `;` between them) and VICERPF_OUT (the result as XML).
    #[test]
    #[ignore]
    fn files_of_several_mods_into_one_entry() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let of = |k: &str| std::env::var(k).unwrap();
        let (a, e) = ctx.open(dir.join(of("VICERPF_ENTRY")).to_str().unwrap()).unwrap();
        let e = e.unwrap();
        let data = a.read(&ctx.exe, &e).unwrap();
        let files: Vec<_> = of("VICERPF_XMLS").split(';').map(|f| (".xml".to_string(), PathBuf::from(f))).collect();
        let name = of("VICERPF_ENTRY").rsplit('/').next().unwrap().to_string();
        let r = entry(&[], ctx.exe.platform, &data, &name, e.virt, &files);
        let text = match r {
            Ok(b) => crate::pso::to_xml(&b, e.virt + (b.len() - data.len()) as u64, &crate::psin::Dict(&|_| None)).unwrap().unwrap(),
            Err(e) => format!("refused: {e:#}"),
        };
        std::fs::write(of("VICERPF_OUT"), text).unwrap();
    }

    #[test]
    fn an_opus_and_a_wav_file_for_one_stream_are_refused() {
        let files = vec![("000_0427cff8.opus".to_string(), PathBuf::from("s/000_0427cff8.opus")), ("000_0427cff8.wav".to_string(), PathBuf::from("s/000_0427cff8.wav"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"ADAT", "s.awc", 0, &files).unwrap_err());
        assert!(err.contains("two files for stream 0"), "{err}");
    }

    #[test]
    fn two_files_for_one_stream_are_refused() {
        let files = vec![("000_0427cff8.opus".to_string(), PathBuf::from("s/000_0427cff8.opus")), ("001_aa.opus".to_string(), PathBuf::from("s/001_aa.opus")), ("000_03bdb978.opus".to_string(), PathBuf::from("s/000_03bdb978.opus"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"ADAT", "s.awc", 0, &files).unwrap_err());
        assert!(err.contains("two files for stream 0") && err.contains("000_0427cff8") && err.contains("000_03bdb978"), "{err}");
        // two mods' folders: not refused here (it goes on to read the files, which do not exist)
        let files = vec![("000_a.opus".to_string(), PathBuf::from("m1/s/000_a.opus")), ("000_a.opus".to_string(), PathBuf::from("m2/s/000_a.opus"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"ADAT", "s.awc", 0, &files).unwrap_err());
        assert!(!err.contains("two files") && err.contains("m1"), "{err}");
    }
}
