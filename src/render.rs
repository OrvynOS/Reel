//! A page in headless Chromium on virtual time → frames → ffmpeg.
//!
//! The page never sees real time. Before its scripts run, requestAnimationFrame, performance.now
//! and Date.now are replaced; for each frame the renderer sets the time, runs frame callbacks
//! (GSAP's ticker, three.js loops), seeks CSS/Web animations and calls `window.seek(t)` (a Reel
//! film defines it). The frame is captured and piped to ffmpeg.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::browser::{dir_router, Browser, BrowserOptions, Route};
use crate::proc::{tail, Wrap};

/// Installed before the page's scripts: virtual time, and the flag Reel films look for.
pub const VIRTUAL_TIME: &str = r#"(() => {
  window.__REEL_RENDER__ = true;
  let now = 0;
  let queue = [];
  let nextId = 1;
  const realRaf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (cb) => { const id = nextId++; queue.push([id, cb]); return id; };
  window.cancelAnimationFrame = (id) => { queue = queue.filter((q) => q[0] !== id); };
  const epoch = 1767225600000; // fixed, so renders repeat exactly
  performance.now = () => now;
  Date.now = () => epoch + now;
  window.__reelSeek = async (t) => {
    now = t * 1000;
    if (window.__reelReady) await window.__reelReady;
    if (window.gsap && window.gsap.ticker && !window.__reelGsap) { window.gsap.ticker.lagSmoothing(0); window.__reelGsap = true; }
    if (typeof window.seek === "function") await window.seek(t);
    for (const a of document.getAnimations()) { try { a.pause(); a.currentTime = now; } catch (e) {} }
    for (let pass = 0; pass < 2; pass++) {
      const run = queue; queue = [];
      for (const [, cb] of run) { try { cb(now); } catch (e) { console.error(String(e)); } }
    }
    await new Promise((r) => realRaf(() => realRaf(r)));
  };
})();"#;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrack {
    pub src: String,
    pub at: f64,
    pub trim: f64,
    #[serde(rename = "for")]
    pub length: Option<f64>,
    pub volume: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub rate: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Cue {
    pub at: f64,
    #[serde(rename = "for")]
    pub length: f64,
    pub text: String,
}

/// What a mounted Reel film reports (`window.__reel`).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Meta {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration: f64,
    pub frames: u32,
    #[serde(default)]
    pub audio: Vec<AudioTrack>,
    #[serde(default)]
    pub captions: Vec<Cue>,
}

// ---------- Audio and captions ----------

/// A track with its local file.
pub struct MixTrack {
    pub track: AudioTrack,
    pub file: PathBuf,
}

/// ffmpeg inputs and a filter that mix `tracks` into one stereo track `duration` seconds long.
/// Inputs are numbered from `first_input` (the video is usually input 0).
pub fn audio_mix(tracks: &[MixTrack], duration: f64, first_input: usize) -> Option<(Vec<OsString>, String)> {
    if tracks.is_empty() {
        return None;
    }
    let mut inputs = Vec::new();
    let mut chains = Vec::new();
    for (i, m) in tracks.iter().enumerate() {
        let a = &m.track;
        inputs.push("-i".into());
        inputs.push(m.file.clone().into_os_string());
        let room = (duration - a.at).max(0.0);
        let len = a.length.unwrap_or(room).min(room);
        let mut f = vec![format!("atrim=start={}{}", a.trim, a.length.map(|l| format!(":duration={:.4}", l * a.rate)).unwrap_or_default()), "asetpts=PTS-STARTPTS".to_string()];
        if a.rate != 1.0 {
            f.push(format!("atempo={}", a.rate));
        }
        f.push(format!("volume={}", a.volume));
        if a.fade_in > 0.0 {
            f.push(format!("afade=t=in:st=0:d={}", a.fade_in));
        }
        if a.fade_out > 0.0 && len > a.fade_out {
            f.push(format!("afade=t=out:st={:.4}:d={}", len - a.fade_out, a.fade_out));
        }
        f.push("aformat=sample_rates=48000:channel_layouts=stereo".into());
        // Lead in with real silence rather than adelay: adelay feeding amix breaks the output's
        // timestamps in some ffmpeg builds.
        if a.at > 0.0 {
            chains.push(format!("anullsrc=r=48000:cl=stereo:d={:.4}[s{i}]", a.at));
            chains.push(format!("[{}:a]{}[c{i}]", first_input + i, f.join(",")));
            chains.push(format!("[s{i}][c{i}]concat=n=2:v=0:a=1[a{i}]"));
        } else {
            chains.push(format!("[{}:a]{}[a{i}]", first_input + i, f.join(",")));
        }
    }
    let labels: String = (0..tracks.len()).map(|i| format!("[a{i}]")).collect();
    let filter = format!("{};{labels}amix=inputs={}:normalize=0:dropout_transition=0,atrim=duration={duration:.4}[aout]", chains.join(";"), tracks.len());
    Some((inputs, filter))
}

fn stamp(s: f64, sep: char) -> String {
    let ms = (s.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms % 3_600_000 / 60_000, ms % 60_000 / 1000, ms % 1000)
}

pub fn to_srt(cues: &[Cue]) -> String {
    cues.iter().enumerate().map(|(i, c)| format!("{}\n{} --> {}\n{}\n", i + 1, stamp(c.at, ','), stamp(c.at + c.length, ','), c.text)).collect::<Vec<_>>().join("\n")
}

pub fn to_vtt(cues: &[Cue]) -> String {
    format!("WEBVTT\n\n{}", cues.iter().map(|c| format!("{} --> {}\n{}\n", stamp(c.at, '.'), stamp(c.at + c.length, '.'), c.text)).collect::<Vec<_>>().join("\n"))
}

// ---------- Capture ----------

pub struct Capture<'a, 'f> {
    pub ffmpeg: &'a Path,
    pub wrap: &'a Wrap,
    pub cwd: &'a Path,
    pub out: &'a Path,
    pub fps: u32,
    /// First frame's time, seconds.
    pub from: f64,
    pub frames: u32,
    pub crf: u8,
    pub audio: Option<(Vec<OsString>, String)>,
    pub on_frame: Option<&'f mut (dyn FnMut(u32, u32) + 'f)>,
}

/// Capture frames from a page already on virtual time and encode them (H.264, yuv420p, faststart).
pub fn capture_video(browser: &mut Browser, c: Capture) -> Result<()> {
    let mut args: Vec<OsString> = ["-hide_banner", "-loglevel", "error", "-y", "-f", "image2pipe", "-vcodec", "mjpeg", "-framerate"].iter().map(OsString::from).collect();
    args.push(c.fps.to_string().into());
    args.extend(["-i", "-"].map(OsString::from));
    if let Some((inputs, filter)) = &c.audio {
        args.extend(inputs.iter().cloned());
        args.extend(["-filter_complex".into(), filter.into(), "-map".into(), "0:v".into(), "-map".into(), "[aout]".into(), "-c:a".into(), "aac".into(), "-b:a".into(), OsString::from("192k")]);
    }
    args.extend(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf"].map(OsString::from));
    args.push(c.crf.to_string().into());
    args.extend(["-preset", "medium", "-movflags", "+faststart", "-t"].map(OsString::from));
    args.push(format!("{:.4}", c.frames as f64 / c.fps as f64).into());
    args.push(c.out.as_os_str().to_owned());

    let mut child = c.wrap.command(c.ffmpeg, &args, c.cwd).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().with_context(|| format!("couldn't start {}", c.ffmpeg.display()))?;
    let stderr = child.stderr.take().unwrap();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::BufReader::new(stderr), &mut s);
        s
    });
    let mut stdin = child.stdin.take().unwrap();
    let mut on_frame = c.on_frame;
    let result = (|| -> Result<()> {
        for f in 0..c.frames {
            if browser.out_of_time() {
                bail!("ran out of time at frame {f} of {}", c.frames);
            }
            browser.evaluate(&format!("window.__reelSeek({})", c.from + f as f64 / c.fps as f64))?;
            let jpeg = browser.screenshot(Some(95), false)?;
            if stdin.write_all(&jpeg).is_err() {
                break; // the encoder stopped; its error is reported below
            }
            if let Some(cb) = on_frame.as_mut() {
                cb(f + 1, c.frames);
            }
        }
        Ok(())
    })();
    drop(stdin);
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let stderr = err_thread.join().unwrap_or_default();
    result?;
    if !status.success() {
        bail!("encoding failed:\n{}", tail(&stderr, 8));
    }
    Ok(())
}

// ---------- A Reel film, start to finish ----------

#[derive(Clone, Debug, Default)]
pub struct Limits {
    pub max_seconds: Option<f64>,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
}

pub type Extra = std::sync::Arc<dyn Fn(&str) -> Option<Route> + Send + Sync>;
pub type Remote = std::sync::Arc<dyn Fn(&Url) -> bool + Send + Sync>;

pub struct FilmOptions {
    pub chrome: PathBuf,
    pub ffmpeg: PathBuf,
    /// Directory served to the page (its files: HTML, images, audio, video).
    pub dir: PathBuf,
    /// The page, relative to `dir`.
    pub entry: String,
    /// Output MP4. Captions go next to it as .srt and .vtt.
    pub out: PathBuf,
    pub profile_dir: PathBuf,
    pub timeout: Duration,
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub crf: u8,
    pub limits: Limits,
    pub wrap: Wrap,
    /// The origin the page is served at (default https://reel.local).
    pub origin: Url,
    pub extra: Option<Extra>,
    pub remote: Option<Remote>,
    pub captions: bool,
}

impl FilmOptions {
    pub fn new(chrome: PathBuf, ffmpeg: PathBuf, dir: PathBuf, entry: impl Into<String>, out: PathBuf, profile_dir: PathBuf) -> Self {
        FilmOptions {
            chrome,
            ffmpeg,
            dir,
            entry: entry.into(),
            out,
            profile_dir,
            timeout: Duration::from_secs(6 * 3600),
            from: None,
            to: None,
            crf: 18,
            limits: Limits::default(),
            wrap: Wrap::none(),
            origin: Url::parse("https://reel.local/").unwrap(),
            extra: None,
            remote: None,
            captions: true,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct FilmReport {
    pub meta: Meta,
    pub frames: u32,
    pub seconds: f64,
    pub captions: Vec<PathBuf>,
    pub errors: Vec<String>,
    pub blocked: Vec<String>,
}

fn page_url(origin: &Url, entry: &str) -> Result<Url> {
    let encoded: Vec<String> = entry.split('/').map(|p| percent_encoding::utf8_percent_encode(p, percent_encoding::NON_ALPHANUMERIC).to_string()).collect();
    Ok(origin.join(&encoded.join("/"))?)
}

/// One exact frame of a video file at `t` seconds, as JPEG, decoded by ffmpeg. Browsers' <video>
/// seeking isn't frame-exact, so a film's video layers ask the renderer for frames instead
/// (`/_reel/frame?src=<file>&t=<seconds>`).
pub fn video_frame(ffmpeg: &Path, wrap: &Wrap, dir: &Path, src: &str, t: f64) -> Result<Vec<u8>> {
    let file = crate::inside(dir, src.trim_start_matches('/')).filter(|p| p.is_file()).with_context(|| format!("{src} isn't one of the film's files"))?;
    let args: Vec<OsString> = vec![
        "-v".into(), "error".into(),
        "-ss".into(), format!("{:.6}", t.max(0.0)).into(),
        "-i".into(), file.into_os_string(),
        "-frames:v".into(), "1".into(),
        "-f".into(), "image2pipe".into(), "-vcodec".into(), "mjpeg".into(), "-q:v".into(), "2".into(),
        "pipe:1".into(),
    ];
    let out = wrap.command(ffmpeg, &args, dir).stdin(Stdio::null()).output()?;
    if !out.status.success() || out.stdout.is_empty() {
        bail!("couldn't read a frame of {src} at {t:.3}s: {}", tail(&String::from_utf8_lossy(&out.stderr), 3));
    }
    Ok(out.stdout)
}

fn film_router(o: &FilmOptions) -> crate::browser::Router {
    let base = dir_router(&o.dir, &o.origin, o.extra.clone(), o.remote.clone());
    let (origin, ffmpeg, wrap, dir) = (o.origin.origin(), o.ffmpeg.clone(), o.wrap.clone(), o.dir.clone());
    std::sync::Arc::new(move |url: &Url| {
        if url.origin() == origin && url.path() == "/_reel/frame" {
            let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
            let (Some(src), Some(t)) = (q.get("src"), q.get("t").and_then(|t| t.parse::<f64>().ok())) else { return Route::Block };
            return match video_frame(&ffmpeg, &wrap, &dir, src, t) {
                Ok(jpeg) => Route::Bytes(jpeg, "image/jpeg"),
                Err(_) => Route::Block,
            };
        }
        base(url)
    })
}

/// Open a page on virtual time and wait for its film (if any) to mount.
pub fn open(o: &FilmOptions) -> Result<(Browser, Option<Meta>, Url)> {
    let router = film_router(o);
    let mut browser = Browser::launch(BrowserOptions { chrome: o.chrome.clone(), profile_dir: o.profile_dir.clone(), cwd: o.dir.clone(), timeout: o.timeout, router, wrap: o.wrap.clone() })?;
    browser.before_load(VIRTUAL_TIME)?;
    let url = page_url(&o.origin, &o.entry)?;
    browser.goto(url.as_str(), o.timeout.min(Duration::from_secs(60)))?;
    let meta = browser.evaluate("(async () => { if (window.__reelReady) await window.__reelReady; return window.__reel || null; })()")?;
    let meta: Option<Meta> = if meta.is_null() { None } else { Some(serde_json::from_value(meta).context("the film's metadata doesn't look right")?) };
    Ok((browser, meta, url))
}

pub fn render_film<'f>(o: &FilmOptions, on_frame: Option<&'f mut (dyn FnMut(u32, u32) + 'f)>) -> Result<FilmReport> {
    let started = Instant::now();
    let (mut browser, meta, page) = open(o)?;
    let Some(meta) = meta else { bail!("the page didn't mount a Reel film (call film(...).mount())") };
    let l = &o.limits;
    if let Some(max) = l.max_seconds {
        if meta.duration > max + 1e-6 {
            bail!("the film is {:.2}s; the limit is {max}s", meta.duration);
        }
    }
    if l.max_width.is_some_and(|w| meta.width > w) || l.max_height.is_some_and(|h| meta.height > h) {
        bail!("the film is {}x{}; the limit is {}x{}", meta.width, meta.height, l.max_width.unwrap_or(0), l.max_height.unwrap_or(0));
    }
    if meta.width % 2 == 1 || meta.height % 2 == 1 {
        bail!("width and height must be even numbers (H.264)");
    }
    let from = o.from.unwrap_or(0.0).max(0.0);
    let to = o.to.unwrap_or(meta.duration).min(meta.duration);
    let frames = (((to - from) * meta.fps as f64).round() as u32).max(1);
    browser.viewport(meta.width, meta.height, 1.0)?;
    browser.evaluate("document.documentElement.style.overflow = 'hidden'; document.body.style.margin = '0'")?;

    // Audio files are the film's own files.
    let router = dir_router(&o.dir, &o.origin, o.extra.clone(), None);
    let mut tracks = Vec::new();
    for a in &meta.audio {
        let url = page.join(&a.src)?;
        let file = match (url.origin() == o.origin.origin()).then(|| router(&url)) {
            Some(Route::File(p)) if p.is_file() => p,
            _ => bail!("audio {} isn't one of the film's files", a.src),
        };
        let mut t = a.clone();
        t.at -= from;
        if t.at + t.length.unwrap_or(f64::INFINITY) <= 0.0 {
            continue;
        }
        if t.at < 0.0 {
            t.trim -= t.at * t.rate;
            t.length = t.length.map(|l| l + t.at);
            t.at = 0.0;
        }
        tracks.push(MixTrack { track: t, file });
    }
    if let Some(parent) = o.out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    capture_video(&mut browser, Capture { ffmpeg: &o.ffmpeg, wrap: &o.wrap, cwd: &o.dir, out: &o.out, fps: meta.fps, from, frames, crf: o.crf, audio: audio_mix(&tracks, to - from, 1), on_frame })?;

    let mut written = Vec::new();
    if o.captions && !meta.captions.is_empty() {
        let cues: Vec<Cue> = meta.captions.iter().map(|c| Cue { at: c.at - from, ..c.clone() }).filter(|c| c.at + c.length > 0.0 && c.at < to - from).collect();
        for (ext, text) in [("srt", to_srt(&cues)), ("vtt", to_vtt(&cues))] {
            let p = o.out.with_extension(ext);
            std::fs::write(&p, text)?;
            written.push(p);
        }
    }
    let report = FilmReport { meta, frames, seconds: started.elapsed().as_secs_f64(), captions: written, errors: browser.errors(), blocked: browser.blocked() };
    browser.close();
    Ok(report)
}

/// One frame of a page (a film, or any page) as PNG.
pub fn render_still(o: &FilmOptions, at: f64, scale: f64) -> Result<(Vec<u8>, Option<Meta>)> {
    let (mut browser, meta, _) = open(o)?;
    let (w, h) = meta.as_ref().map(|m| (m.width, m.height)).unwrap_or((1280, 720));
    browser.viewport(w, h, scale)?;
    browser.evaluate("document.documentElement.style.overflow = 'hidden'; document.body.style.margin = '0'")?;
    browser.evaluate(&format!("window.__reelSeek({at})"))?;
    let png = browser.screenshot(None, false)?;
    browser.close();
    Ok((png, meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_format() {
        let cues = vec![Cue { at: 0.2, length: 1.25, text: "Hello".into() }, Cue { at: 3661.5, length: 1.0, text: "Later".into() }];
        assert_eq!(to_srt(&cues), "1\n00:00:00,200 --> 00:00:01,450\nHello\n\n2\n01:01:01,500 --> 01:01:02,500\nLater\n");
        assert!(to_vtt(&cues).starts_with("WEBVTT\n\n00:00:00.200 --> 00:00:01.450\nHello\n"));
    }

    #[test]
    fn audio_mix_places_and_fades() {
        let track = AudioTrack { src: "a.wav".into(), at: 0.5, trim: 0.2, length: None, volume: 0.8, fade_in: 0.2, fade_out: 0.5, rate: 1.0 };
        let (inputs, filter) = audio_mix(&[MixTrack { track, file: "a.wav".into() }], 3.0, 1).unwrap();
        assert_eq!(inputs.len(), 2);
        assert!(filter.starts_with("anullsrc=r=48000:cl=stereo:d=0.5000[s0];[1:a]atrim=start=0.2,"));
        assert!(filter.contains("[s0][c0]concat=n=2:v=0:a=1[a0]"));
        assert!(filter.contains("afade=t=out:st=2.0000:d=0.5"));
        assert!(filter.ends_with("atrim=duration=3.0000[aout]"));
        assert!(audio_mix(&[], 3.0, 1).is_none());
    }

    #[test]
    fn meta_parses_from_the_runtime() {
        let m: Meta = serde_json::from_str(r##"{"reel":1,"width":640,"height":360,"fps":24,"duration":3,"frames":72,"background":"#000","audio":[{"src":"t.wav","at":0.5,"trim":0,"volume":1,"fadeIn":0,"fadeOut":0,"rate":1}],"captions":[{"at":0,"for":1,"text":"x"}]}"##).unwrap();
        assert_eq!((m.width, m.fps, m.audio[0].length, m.captions[0].length), (640, 24, None, 1.0));
    }
}
