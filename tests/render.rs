//! Renders examples/launch for real (needs CHROME_PATH or a usual Chromium, and FFMPEG_PATH).
//! Checks: duration and streams, frame-accurate motion, a frame-exact video layer, audio where the
//! film puts it (silent before), captions files, a sub-range, a still, repeatable output, limits.

use std::path::{Path, PathBuf};
use std::process::Command;

use reel::browser::find_chrome;
use reel::render::{render_film, render_still, FilmOptions, Limits};

fn tools() -> Option<(PathBuf, PathBuf, PathBuf)> {
    let chrome = find_chrome()?;
    let ffmpeg = PathBuf::from(std::env::var_os("FFMPEG_PATH")?);
    let ffprobe = std::env::var_os("FFPROBE_PATH").map(PathBuf::from).unwrap_or_else(|| ffmpeg.with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }));
    Some((chrome, ffmpeg, ffprobe))
}

fn run(cmd: &Path, args: &[&str]) -> Vec<u8> {
    let out = Command::new(cmd).args(args).output().unwrap();
    assert!(out.status.success(), "{}: {}", cmd.display(), String::from_utf8_lossy(&out.stderr));
    out.stdout
}

fn stderr_of(cmd: &Path, args: &[&str]) -> String {
    String::from_utf8_lossy(&Command::new(cmd).args(args).output().unwrap().stderr).into_owned()
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[test]
fn renders_the_launch_example() {
    let Some((chrome, ffmpeg, ffprobe)) = tools() else {
        eprintln!("skipped: needs Chromium and FFMPEG_PATH");
        return;
    };
    let dir = std::env::temp_dir().join(format!("reel-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/launch/index.html"), dir.join("index.html")).unwrap();
    run(&ffmpeg, &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=24:duration=4", "-f", "lavfi", "-i", "sine=frequency=220:duration=4", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", &s(&dir.join("clip.mp4"))]);
    run(&ffmpeg, &["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=660:duration=5", &s(&dir.join("tone.wav"))]);

    let opts = |out: &str, profile: &str| FilmOptions::new(chrome.clone(), ffmpeg.clone(), dir.clone(), "index.html", dir.join("out").join(out), dir.join(profile));
    let out = dir.join("out/launch.mp4");
    let report = render_film(&opts("launch.mp4", ".p1"), None).unwrap();
    assert!(report.errors.is_empty() && report.blocked.is_empty(), "page errors {:?} blocked {:?}", report.errors, report.blocked);

    // Duration and streams.
    let probe: serde_json::Value = serde_json::from_slice(&run(&ffprobe, &["-v", "error", "-show_format", "-show_streams", "-of", "json", &s(&out)])).unwrap();
    let duration: f64 = probe["format"]["duration"].as_str().unwrap().parse().unwrap();
    assert!((duration - 3.0).abs() < 0.06, "duration {duration}");
    let streams = probe["streams"].as_array().unwrap();
    assert!(streams.iter().any(|x| x["codec_name"] == "h264" && x["width"] == 640));
    assert!(streams.iter().any(|x| x["codec_name"] == "aac"));

    // Motion: the marker is tweened 0 → 600px over 3s; at frame f its left edge is at 200·f/24.
    let marker_x = |file: &Path, t: f64| -> i64 {
        let px = run(&ffmpeg, &["-v", "error", "-ss", &t.to_string(), "-i", &s(file), "-frames:v", "1", "-vf", "crop=640:2:0:60", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
        (0..640).find(|&x| px[x * 3] < 140 && px[x * 3 + 1] > 160 && px[x * 3 + 2] > 120).map(|x| x as i64).unwrap_or(-1)
    };
    for t in [0.0, 0.75, 1.5, 2.25, 2.9] {
        let want = 200.0 * (t * 24.0_f64).round() / 24.0;
        let got = marker_x(&out, t);
        assert!((got as f64 - want).abs() <= 3.0, "marker at {t}s: {got}px, want {want}px");
    }

    // The video layer (bottom-right, 192x108) shows the clip's exact frame: trim 0.5 + (t - 1.2).
    // Compare it with the source frame scaled to the same size.
    let gray = |file: &Path, t: f64, crop: &str| run(&ffmpeg, &["-v", "error", "-ss", &t.to_string(), "-i", &s(file), "-frames:v", "1", "-vf", &format!("{crop}scale=48:27,format=gray"), "-f", "rawvideo", "pipe:1"]);
    let diff = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum::<u64>() / a.len() as u64;
    let pip_at = |t: f64| gray(&out, t, "crop=192:108:428:232,");
    let src_at = |t: f64| gray(&dir.join("clip.mp4"), t, "");
    let (p1, p2) = (pip_at(1.5), pip_at(2.0));
    let right = diff(&p1, &src_at(0.8));
    let wrong = diff(&p1, &src_at(0.0));
    assert!(right < wrong && right < 25, "video layer at 1.5s should be clip frame 0.8s (diff {right}) not 0s (diff {wrong})");
    assert!(diff(&p2, &src_at(1.3)) < diff(&p2, &src_at(0.8)), "video layer should advance");

    // Audio: silent before the tone starts at 0.5s, loud after.
    let mean_db = |from: f64, to: f64| -> f64 {
        let e = stderr_of(&ffmpeg, &["-hide_banner", "-nostats", "-i", &s(&out), "-map", "0:a", "-af", &format!("atrim={from}:{to},volumedetect"), "-f", "null", "-"]);
        e.split("mean_volume: ").nth(1).and_then(|r| r.split(' ').next()).map(|v| if v == "-inf" { f64::NEG_INFINITY } else { v.parse().unwrap_or(f64::NAN) }).unwrap_or(f64::NAN)
    };
    let (before, after) = (mean_db(0.0, 0.45), mean_db(0.8, 1.1));
    assert!(before < -60.0 && after > -30.0, "audio before {before} dB, after {after} dB");

    // Captions.
    let srt = std::fs::read_to_string(dir.join("out/launch.srt")).unwrap();
    assert!(srt.contains("00:00:00,200 --> 00:00:01,400\nAgents that earn their keep"), "{srt}");
    assert!(dir.join("out/launch.vtt").exists());

    // A sub-range starts where asked.
    let mut part = opts("part.mp4", ".p2");
    part.from = Some(1.5);
    part.to = Some(2.5);
    part.captions = false;
    render_film(&part, None).unwrap();
    assert!((marker_x(&dir.join("out/part.mp4"), 0.0) - 300).abs() <= 3);

    // A still is the film's size.
    let (png, meta) = render_still(&opts("x.png", ".p3"), 1.5, 1.0).unwrap();
    assert_eq!((u32::from_be_bytes(png[16..20].try_into().unwrap()), u32::from_be_bytes(png[20..24].try_into().unwrap())), (640, 360));
    assert_eq!(meta.unwrap().duration, 3.0);

    // Repeatable: the same film, the same frames.
    let mut again = opts("again.mp4", ".p4");
    again.captions = false;
    render_film(&again, None).unwrap();
    let frames = |f: &Path| run(&ffmpeg, &["-v", "error", "-i", &s(f), "-map", "0:v", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"]);
    assert!(frames(&out) == frames(&dir.join("out/again.mp4")), "renders differ");

    // Limits refuse before rendering.
    let mut limited = opts("x.mp4", ".p5");
    limited.limits = Limits { max_seconds: Some(2.0), ..Default::default() };
    let err = render_film(&limited, None).unwrap_err().to_string();
    assert!(err.contains("the limit is 2s"), "{err}");

    let _ = std::fs::remove_dir_all(&dir);
}
