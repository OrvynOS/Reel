//! Reel: make videos with code.
//!
//! A film is an HTML page whose scenes are functions of time (written with Reel's in-page
//! runtime, `runtime/`, served to the page at `/_reel/reel.js`). This crate renders it: headless
//! Chromium on virtual time, one frame at a time, encoded with ffmpeg, with the film's audio mixed
//! and its captions exported as SRT and VTT. Any HTML animation (GSAP, CSS, three.js) renders the
//! same way.
//!
//! ```no_run
//! use reel::{render::{render_film, FilmOptions}, browser::find_chrome};
//! let opts = FilmOptions::new(find_chrome().unwrap(), "ffmpeg".into(), "film".into(), "index.html", "out.mp4".into(), std::env::temp_dir().join("reel-profile"));
//! let report = render_film(&opts, None).unwrap();
//! println!("{} frames", report.frames);
//! ```

pub mod browser;
pub mod proc;
pub mod render;

use std::path::{Component, Path, PathBuf};

/// Reel's in-page runtime (an ES module), served to pages at /_reel/reel.js.
pub const RUNTIME_JS: &str = include_str!("../runtime/dist/reel.js");

/// Content type by file extension.
pub fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json" | "excalidraw") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("avif") => "image/avif",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("glb") => "model/gltf-binary",
        Some("gltf") => "model/gltf+json",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("ogg") => "audio/ogg",
        Some("srt") => "text/plain; charset=utf-8",
        Some("vtt") => "text/vtt; charset=utf-8",
        Some("md" | "txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// `rel` under `root`, or None if it would leave it (no absolute paths, no `..`).
pub fn inside(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = root.to_path_buf();
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside() {
        let root = Path::new("/srv/film");
        assert_eq!(inside(root, "a/b.png"), Some(root.join("a").join("b.png")));
        assert_eq!(inside(root, "./a.png"), Some(root.join("a.png")));
        assert_eq!(inside(root, "../etc/passwd"), None);
        assert_eq!(inside(root, "a/../../x"), None);
        assert_eq!(inside(root, "/etc/passwd"), None);
    }

    #[test]
    fn runtime_is_embedded() {
        assert!(RUNTIME_JS.contains("__REEL_RENDER__") && RUNTIME_JS.contains("export"));
    }
}
