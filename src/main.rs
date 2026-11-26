//! reel render  <page.html> [-o out.mp4] [--from s] [--to s] [--crf n]
//! reel still   <page.html> --at s [-o frame.png] [--scale n]
//! reel preview <page.html> [--port n]

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use reel::browser::{dir_router, find_chrome, Route};
use reel::render::{render_film, render_still, FilmOptions};

const USAGE: &str = "Reel: make videos with code.

  reel render  <page.html> [-o out.mp4] [--from s] [--to s] [--crf 18]
  reel still   <page.html> --at <seconds> [-o frame.png] [--scale 1]
  reel preview <page.html> [--port 4321]

The page's folder is served to it; import Reel from \"/_reel/reel.js\".
Chromium: CHROME_PATH or a usual install. ffmpeg: FFMPEG_PATH or on PATH.";

struct Args(Vec<String>);

impl Args {
    fn flag(&self, names: &[&str]) -> Option<&str> {
        self.0.iter().position(|a| names.contains(&a.as_str())).and_then(|i| self.0.get(i + 1)).map(String::as_str)
    }
    fn num(&self, names: &[&str]) -> Result<Option<f64>> {
        self.flag(names).map(|v| v.parse::<f64>().with_context(|| format!("{} must be a number", names[0]))).transpose()
    }
}

fn ffmpeg() -> PathBuf {
    std::env::var_os("FFMPEG_PATH").filter(|p| !p.is_empty()).map(PathBuf::from).unwrap_or_else(|| "ffmpeg".into())
}

fn temp_profile() -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    std::env::temp_dir().join(format!("reel-{}-{nanos}", std::process::id()))
}

fn split_page(page: &str) -> Result<(PathBuf, String)> {
    let file = Path::new(page).canonicalize().with_context(|| format!("{page} not found"))?;
    let dir = file.parent().context("the page has no folder")?.to_path_buf();
    let entry = file.file_name().context("not a file")?.to_string_lossy().into_owned();
    Ok((dir, entry))
}

fn main() {
    if let Err(e) = run() {
        eprintln!("reel: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args = Args(std::env::args().skip(1).collect());
    let (Some(command), Some(page)) = (args.0.first().cloned(), args.0.get(1).cloned()) else {
        println!("{USAGE}");
        return Ok(());
    };
    let (dir, entry) = split_page(&page)?;
    let stem = Path::new(&entry).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or("film".into());

    match command.as_str() {
        "render" => {
            let chrome = find_chrome().context("Chromium not found: set CHROME_PATH")?;
            let out = PathBuf::from(args.flag(&["-o", "--out"]).map(String::from).unwrap_or(format!("{stem}.mp4")));
            let out = std::env::current_dir()?.join(out);
            let profile = temp_profile();
            let mut o = FilmOptions::new(chrome, ffmpeg(), dir, entry, out.clone(), profile.clone());
            o.from = args.num(&["--from"])?;
            o.to = args.num(&["--to"])?;
            if let Some(crf) = args.num(&["--crf"])? {
                o.crf = crf.clamp(0.0, 51.0) as u8;
            }
            let mut last = u32::MAX;
            let mut progress = |f: u32, total: u32| {
                let pct = f * 100 / total.max(1);
                if pct != last || f == total {
                    last = pct;
                    print!("\r{pct}% ({f}/{total} frames)");
                    let _ = std::io::stdout().flush();
                }
            };
            let r = render_film(&o, Some(&mut progress));
            let _ = std::fs::remove_dir_all(&profile);
            let r = r?;
            println!();
            for e in &r.errors {
                eprintln!("page error: {e}");
            }
            for b in &r.blocked {
                eprintln!("blocked: {b} (pages can only load their own files)");
            }
            let caps: Vec<String> = r.captions.iter().filter_map(|c| c.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
            println!(
                "{}: {}x{} @ {} fps, {} frames in {:.1}s{}",
                out.display(),
                r.meta.width,
                r.meta.height,
                r.meta.fps,
                r.frames,
                r.seconds,
                if caps.is_empty() { String::new() } else { format!("; captions: {}", caps.join(", ")) }
            );
        }
        "still" => {
            let chrome = find_chrome().context("Chromium not found: set CHROME_PATH")?;
            let Some(at) = args.num(&["--at"])? else { bail!("still needs --at <seconds>") };
            let out = std::env::current_dir()?.join(args.flag(&["-o", "--out"]).map(String::from).unwrap_or(format!("{stem}-{at}s.png")));
            let profile = temp_profile();
            let o = FilmOptions::new(chrome, ffmpeg(), dir, entry, out.clone(), profile.clone());
            let r = render_still(&o, at, args.num(&["--scale"])?.unwrap_or(1.0));
            let _ = std::fs::remove_dir_all(&profile);
            std::fs::write(&out, r?.0)?;
            println!("{}", out.display());
        }
        "preview" => preview(&dir, &entry, args.num(&["--port"])?.unwrap_or(4321.0) as u16)?,
        _ => println!("{USAGE}"),
    }
    Ok(())
}

/// Serve the page's folder (and the runtime) on localhost; the film shows a player when not rendering.
fn preview(dir: &Path, entry: &str, port: u16) -> Result<()> {
    let origin = url::Url::parse(&format!("http://localhost:{port}/"))?;
    let router = dir_router(dir, &origin, None, None);
    let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| anyhow::anyhow!("couldn't listen on {port}: {e}"))?;
    println!("Preview: http://localhost:{port}/  (space: play/pause, ←/→: a frame, shift: a second)");
    for req in server.incoming_requests() {
        let path = if req.url() == "/" { format!("/{entry}") } else { req.url().split('?').next().unwrap_or("/").to_string() };
        let url = origin.join(&path).unwrap_or_else(|_| origin.clone());
        let (body, mime) = match router(&url) {
            Route::File(p) => match std::fs::read(&p) {
                Ok(b) => (b, reel::mime_of(&p)),
                Err(_) => {
                    let _ = req.respond(tiny_http::Response::from_string("not found").with_status_code(404));
                    continue;
                }
            },
            Route::Bytes(b, m) => (b, m),
            _ => {
                let _ = req.respond(tiny_http::Response::from_string("not found").with_status_code(404));
                continue;
            }
        };
        let header = tiny_http::Header::from_bytes("content-type", mime).unwrap();
        let no_store = tiny_http::Header::from_bytes("cache-control", "no-store").unwrap();
        let _ = req.respond(tiny_http::Response::from_data(body).with_header(header).with_header(no_store));
    }
    Ok(())
}
