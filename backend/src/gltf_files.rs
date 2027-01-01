//! What a glTF from a stranger may make this app do: open the files beside it and nothing else, and hang its nodes in a tree.

use anyhow::{ensure, Context, Result};
use std::path::{Component, Path, PathBuf};

/// Whether a file's name in a glTF leads to a place in the glTF's own folder. The reader takes `%2e` and the like for what they stand for.
fn inside(uri: &str) -> bool {
    let b = uri.as_bytes();
    let (mut plain, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| uri.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        plain.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    let plain = String::from_utf8_lossy(&plain).replace('\\', "/");
    !plain.contains(':') && !plain.starts_with('/') && Path::new(&plain).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// The file a glTF names `uri`, beside it; None for one in the glTF itself, and for one elsewhere.
pub fn beside(folder: &Path, uri: &str) -> Option<PathBuf> {
    (!uri.starts_with("data:") && inside(uri)).then(|| folder.join(uri.replace("%20", " ")))
}

/// Refuses a glTF that names files outside its folder (another PC's, even), or whose nodes go round in a ring.
pub fn check(doc: &gltf::Document) -> Result<()> {
    let uris = doc.buffers().filter_map(|b| if let gltf::buffer::Source::Uri(u) = b.source() { Some(u) } else { None });
    let pictures = doc.images().filter_map(|i| if let gltf::image::Source::Uri { uri, .. } = i.source() { Some(uri) } else { None });
    for uri in uris.chain(pictures) {
        ensure!(uri.starts_with("data:") || inside(uri), "the glTF names a file outside its folder ({}), which is not opened", uri.chars().take(80).collect::<String>());
    }
    // every node has one parent at most, and is not its own ancestor
    let mut parent: Vec<Option<usize>> = vec![None; doc.nodes().count()];
    for n in doc.nodes() {
        for c in n.children() {
            ensure!(parent[c.index()].replace(n.index()).is_none(), "the glTF has node {} in two places", c.index());
        }
    }
    for start in 0..parent.len() {
        let (mut at, mut steps) = (start, 0);
        while let Some(up) = parent[at] {
            (at, steps) = (up, steps + 1);
            ensure!(steps <= parent.len(), "the glTF has a node inside itself");
        }
    }
    Ok(())
}

/// A glTF file, looked over.
pub fn open(path: &Path) -> Result<gltf::Gltf> {
    let g = gltf::Gltf::from_slice(&std::fs::read(path).with_context(|| format!("reading {}", path.display()))?)?;
    check(&g.document)?;
    Ok(g)
}

/// A glTF file with its buffers and pictures, looked over first.
pub fn import(path: &Path) -> Result<(gltf::Document, Vec<gltf::buffer::Data>, Vec<gltf::image::Data>)> {
    let g = open(path)?;
    let buffers = gltf::import_buffers(&g.document, path.parent(), g.blob)?;
    let images = gltf::import_images(&g.document, path.parent(), &buffers)?;
    Ok((g.document, buffers, images))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(json: &str) -> Result<()> {
        check(&gltf::Gltf::from_slice_without_validation(json.as_bytes()).unwrap().document)
    }

    #[test]
    fn files_outside_the_folder_are_refused() {
        for good in ["scene.bin", "textures/a b.png", "./x.bin", "a%20b.bin"] {
            assert!(inside(good), "{good}");
        }
        for bad in ["//host/share/x.bin", "\\\\host\\x", "C:/x.bin", "../x.bin", "a/../../x", "%2e%2e/x", "file:///c:/x", "%5c%5chost/x", "/x"] {
            assert!(!inside(bad), "{bad}");
            assert!(beside(Path::new("d"), bad).is_none());
        }
        let with = |uri: &str| of(&format!(r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":4,"uri":"{uri}"}}]}}"#));
        assert!(with("scene.bin").is_ok() && with("data:application/octet-stream;base64,AAAAAA==").is_ok());
        assert!(with("//host/share/x.bin").is_err());
    }

    #[test]
    fn a_node_in_itself_is_refused() {
        let nodes = |n: &str| of(&format!(r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":{n}}}"#));
        assert!(nodes(r#"[{"children":[1,2]},{},{}]"#).is_ok());
        assert!(nodes(r#"[{"children":[0]}]"#).is_err());
        assert!(nodes(r#"[{"children":[1]},{"children":[0]}]"#).is_err());
        assert!(nodes(r#"[{"children":[1,2]},{"children":[2]},{}]"#).is_err());
    }
}
