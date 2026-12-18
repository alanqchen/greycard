//! The window's frames while a raw opens, and while a slider's develops
//! run: a measurement of what a zoom or a pan waits for on the queue it
//! shares with the develop.
//!
//! ```text
//! cargo run --release -p greycard-engine --example smooth -- path/to/frame.3fr open
//! ```
//!
//! The worker opens the frame as the editor's does, on its own thread
//! and on a context of the window's device. A second thread stands in
//! for the window: every 60th of a second it draws the viewport's frame
//! on that device (the camera's picture while the open runs, then the
//! develop's), zooming and panning, and waits for it as a present does.
//! A frame's time is from its draw's start to its work done.
//!
//! Modes: `open` (the frames of an open), `drag` (the frames of a
//! slider's develops after it; `SMOOTH_DRAG=lens` moves the lens's
//! distortion in place of the Clarity), and `quiet` (the open's time
//! with no window drawing).
//!
//! `SMOOTH_PACES` names the stage budgets to run in turn, `;` between
//! them: `off` (every stage as it was), a count of milliseconds (that
//! budget always), or one with `d` after it (that budget while the
//! window draws). `SMOOTH_RUNS` is the runs of each (3), `SMOOTH_CA`
//! `1`, `0` or `both`, and `SMOOTH_OUT` a folder for every frame's line.
//!
//! A measurement, not a test: it prints what it timed and asserts
//! nothing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use greycard_edit::Edit;
use greycard_engine::worker::{Developed, Job, Outcome, Seen, Worker};
use greycard_gpu::wgpu;
use greycard_gpu::{Context, Pacing, probe};
use greycard_viewport::render::{Renderer, Tile, View};

/// The view, physical pixels.
const VIEW: (u32, u32) = (2560, 1600);

const FRAME: Duration = Duration::from_micros(16_667);

fn load() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn env_or<T: std::str::FromStr>(name: &str, or: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(or)
}

/// A develop delivered: when, its generation, whether a settle follows.
struct Landed {
    at: Instant,
    generation: u64,
    settles: bool,
    image: Developed,
    guide: Arc<greycard_render::finish::Guide>,
}

/// What the window's thread draws.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Draws {
    Nothing = 0,
    Drawing = 1,
    Stop = 2,
}

/// A frame of the window: when its draw began, how late that was after
/// its tick, how long the draw's call took (its encoding and its
/// submit), and how long until its work was done; all but the first in
/// milliseconds. `landed` for a frame that took a new picture in.
struct Shown {
    at: Instant,
    late: f64,
    call: f64,
    done: f64,
    landed: bool,
}

/// The window's side: the pictures it is handed, and the frames it drew.
#[derive(Default)]
struct Window {
    /// The camera's picture, to stand in until a develop lands.
    preview: Option<(u32, u32, Vec<u8>)>,
    /// A develop's picture to take in on the next frame.
    next: Option<(Developed, Arc<greycard_render::finish::Guide>)>,
    /// Back to the camera's picture, for the next open.
    reset: bool,
    frames: Vec<Shown>,
}

/// The zoom and the middle of the view at `t` seconds over a `w` by `h`
/// picture: a zoom in and out between the fit and three times it, and a
/// pan around the picture's middle.
fn view_at(t: f32, (w, h): (f32, f32)) -> (f32, (f32, f32)) {
    let fit = (VIEW.0 as f32 / w).min(VIEW.1 as f32 / h);
    let zoom = fit * (2.0 + (t * 2.1).sin());
    let reach = 0.2;
    let center = (
        w * (0.5 + reach * (t * 1.3).cos()),
        h * (0.5 + reach * (t * 1.7).sin()),
    );
    (zoom, center)
}

/// What a view shows of its picture, as the window tells the worker.
fn seen_of(zoom: f32, center: (f32, f32), (w, h): (f32, f32)) -> Seen {
    let (hw, hh) = (VIEW.0 as f32 / zoom / 2.0, VIEW.1 as f32 / zoom / 2.0);
    Seen {
        rect: [
            (center.0 - hw) / w,
            (center.1 - hh) / h,
            (center.0 + hw) / w,
            (center.1 + hh) / h,
        ]
        .map(|v| v.clamp(0.0, 1.0)),
        zoom,
    }
}

/// The window's thread: a frame every 60th of a second while `draws`
/// says so.
fn window(
    device: wgpu::Device,
    queue: wgpu::Queue,
    worker: Arc<Worker>,
    shared: Arc<Mutex<Window>>,
    draws: Arc<AtomicU8>,
    tell: Arc<AtomicBool>,
    full: (f32, f32),
) {
    let mut renderer = Renderer::new(&device, &queue);
    let edit = Edit::default();
    let mut encoded: Option<(wgpu::Texture, (u32, u32))> = None;
    let mut developed = false;
    let began = Instant::now();
    let mut tick = Instant::now();
    loop {
        match draws.load(Ordering::Acquire) {
            2 => return,
            0 => {
                std::thread::sleep(Duration::from_millis(2));
                tick = Instant::now();
                continue;
            }
            _ => {}
        }
        let now = Instant::now();
        if tick > now {
            std::thread::sleep(tick - now);
        }
        let at = Instant::now();
        let late = at.duration_since(tick).as_secs_f64() * 1e3;
        // The picture handed over since the last frame.
        let mut landed = false;
        {
            let mut w = shared.lock().expect("the window");
            if let Some((pw, ph, rgba)) = w.preview.take() {
                encoded = Some((renderer.encoded_texture(pw, ph, &rgba), (pw, ph)));
            }
            if std::mem::take(&mut w.reset) {
                developed = false;
            }
            if let Some((image, guide)) = w.next.take() {
                match image {
                    // A held slider's reduced picture: the example
                    // holds no slider, but draws one as it comes.
                    Developed::Texture(t) | Developed::Reduced { texture: t, .. } => {
                        renderer.set_source(t)
                    }
                    Developed::Halves(h) => {
                        renderer.upload(&h);
                    }
                }
                renderer.set_guide(&guide);
                developed = true;
                landed = true;
            }
        }
        let t = at.duration_since(began).as_secs_f32();
        let (zoom, center) = view_at(t, full);
        if tell.load(Ordering::Relaxed) {
            worker.set_seen(Some(seen_of(zoom, center, full)));
        }
        if developed {
            let view = View {
                zoom,
                center,
                plane: full,
                frame_size: full,
                ..View::with_look(&edit)
            };
            let _ = renderer.render(VIEW.0, VIEW.1, &view);
        } else if let Some((texture, (pw, ph))) = &encoded {
            // The camera's picture in its own pixels, standing for the
            // frame's.
            let scale = *pw as f32 / full.0;
            let view = View {
                zoom: zoom / scale,
                pixel: scale,
                center: (center.0 * scale, center.1 * scale),
                plane: (*pw as f32, *ph as f32),
                frame_size: (*pw as f32, *ph as f32),
                ..View::blank()
            };
            let tile = Tile {
                texture,
                full: (*pw, *ph),
                view,
                rect: (0, 0, VIEW.0, VIEW.1),
            };
            let _ = renderer.render_encoded(VIEW.0, VIEW.1, [0.1; 3], &[tile], None);
        }
        let call = at.elapsed().as_secs_f64() * 1e3;
        // The frame's own work waited for, behind whatever the queue
        // held ahead of it, as a present waits.
        let sent = queue.submit([]);
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: Some(sent),
            timeout: None,
        });
        let done = at.elapsed().as_secs_f64() * 1e3;
        shared.lock().expect("the window").frames.push(Shown {
            at,
            late,
            call,
            done,
            landed,
        });
        // The next tick not yet passed, as a display's refresh.
        let now = Instant::now();
        while tick <= now {
            tick += FRAME;
        }
    }
}

/// A stage budget by its name: `off`, `8`, or `8d`.
fn pacing_named(name: &str) -> Pacing {
    let ms = |s: &str| Duration::from_secs_f64(s.parse::<f64>().expect("milliseconds") / 1e3);
    match name {
        "off" => Pacing::Off,
        n if n.ends_with('d') => Pacing::WhileDrawing(ms(&n[..n.len() - 1])),
        n => Pacing::Always(ms(n)),
    }
}

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

/// The stage each instant fell in, from the marks.
fn stage_at(marks: &[(Instant, &'static str)], at: Instant) -> &'static str {
    match marks.partition_point(|(t, _)| *t <= at) {
        0 => "before",
        i => marks[i - 1].1,
    }
}

/// What a run measured.
#[derive(Default)]
struct Run {
    /// From the job sent to its first picture, and to its last.
    first: f64,
    settled: f64,
    /// Each stage's seconds, by the marks.
    stages: Vec<(&'static str, f64)>,
    /// Each frame's time, and the stage it began in.
    frames: Vec<(f64, f64, f64, &'static str)>,
}

fn stages_of(marks: &[(Instant, &'static str)], end: Instant) -> Vec<(&'static str, f64)> {
    let mut out: Vec<(&'static str, f64)> = Vec::new();
    for (i, (at, name)) in marks.iter().enumerate() {
        let until = marks.get(i + 1).map_or(end, |m| m.0);
        let s = until.duration_since(*at).as_secs_f64();
        match out.iter_mut().find(|(n, _)| n == name) {
            Some(e) => e.1 += s,
            None => out.push((name, s)),
        }
    }
    out
}

fn median(of: &mut [f64]) -> (f64, f64, f64) {
    if of.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    of.sort_by(f64::total_cmp);
    (of[0], of[of.len() / 2], of[of.len() - 1])
}

/// Print what the runs of one case measured.
fn report(case: &str, runs: &[Run], out: Option<&Path>) {
    let (lo, mid, hi) = median(&mut runs.iter().map(|r| r.first).collect::<Vec<_>>());
    let (slo, smid, shi) = median(&mut runs.iter().map(|r| r.settled).collect::<Vec<_>>());
    println!(
        "== {case}: first picture {mid:.3} s ({lo:.3}-{hi:.3}), settled {smid:.3} s ({slo:.3}-{shi:.3}), of {} runs; load {}",
        runs.len(),
        load()
    );
    let mut names: Vec<&'static str> = Vec::new();
    for r in runs {
        for (n, _) in &r.stages {
            if !names.contains(n) {
                names.push(n);
            }
        }
    }
    let line: Vec<String> = names
        .iter()
        .map(|n| {
            let mut v: Vec<f64> = runs
                .iter()
                .map(|r| r.stages.iter().find(|(m, _)| m == n).map_or(0.0, |s| s.1))
                .collect();
            format!("{n} {:.3}", median(&mut v).1)
        })
        .collect();
    println!("   stages, median s: {}", line.join("; "));
    let frames: Vec<&(f64, f64, f64, &'static str)> = runs.iter().flat_map(|r| &r.frames).collect();
    if frames.is_empty() {
        return;
    }
    let mut done: Vec<f64> = frames.iter().map(|f| f.2).collect();
    done.sort_by(f64::total_cmp);
    let over = |ms: f64| done.iter().filter(|&&d| d > ms).count();
    println!(
        "   frames {}: p50 {:.1} p95 {:.1} p99 {:.1} worst {:.1} ms; over 16.7 ms {}, over 33 ms {}, over 50 ms {}, over 100 ms {}",
        done.len(),
        percentile(&done, 0.5),
        percentile(&done, 0.95),
        percentile(&done, 0.99),
        done[done.len() - 1],
        over(16.7),
        over(33.3),
        over(50.0),
        over(100.0)
    );
    let mut late: Vec<f64> = frames.iter().map(|f| f.0).collect();
    late.sort_by(f64::total_cmp);
    println!(
        "   a frame's start after its tick: p99 {:.1}, worst {:.1} ms",
        percentile(&late, 0.99),
        late[late.len() - 1]
    );
    // By the stage a frame began in.
    let mut by: Vec<(&'static str, Vec<f64>)> = Vec::new();
    for f in &frames {
        match by.iter_mut().find(|(n, _)| *n == f.3) {
            Some(e) => e.1.push(f.2),
            None => by.push((f.3, vec![f.2])),
        }
    }
    for (name, mut v) in by {
        v.sort_by(f64::total_cmp);
        println!(
            "     {name:<30} frames {:4}  p50 {:6.1}  worst {:6.1} ms  over 16.7: {:3}  over 33: {:3}",
            v.len(),
            percentile(&v, 0.5),
            v[v.len() - 1],
            v.iter().filter(|&&d| d > 16.7).count(),
            v.iter().filter(|&&d| d > 33.3).count()
        );
    }
    if let Some(dir) = out {
        let mut csv = String::from("run,late_ms,call_ms,done_ms,stage\n");
        for (i, r) in runs.iter().enumerate() {
            for (late, call, done, stage) in &r.frames {
                csv.push_str(&format!("{i},{late:.2},{call:.2},{done:.2},{stage}\n"));
            }
        }
        let name: String = case
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        let _ = std::fs::write(dir.join(format!("{name}.csv")), csv);
    }
}

/// The harness's hold of the worker and the window.
struct Bench {
    worker: Arc<Worker>,
    landed: Receiver<Landed>,
    shared: Arc<Mutex<Window>>,
    draws: Arc<AtomicU8>,
    generation: u64,
    links: PathBuf,
    opens: usize,
}

impl Bench {
    /// Wait for the develop of `generation` that no settle follows,
    /// handing each picture to the window; when the first landed and
    /// when the last.
    fn settled(&mut self, generation: u64) -> (Instant, Instant) {
        let mut first = None;
        loop {
            let l = self
                .landed
                .recv_timeout(Duration::from_secs(300))
                .expect("a develop");
            if l.generation != generation {
                continue;
            }
            first.get_or_insert(l.at);
            self.shared.lock().expect("the window").next = Some((l.image, l.guide));
            if !l.settles {
                return (first.expect("set"), l.at);
            }
        }
    }

    /// Open `path` under `edit` by a name of its own, so the worker
    /// takes no base it kept of the last open.
    fn open(&mut self, path: &Path, edit: &Edit) -> (Instant, PathBuf, u64) {
        self.opens += 1;
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("raw");
        let link = self.links.join(format!("open-{}.{ext}", self.opens));
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(path, &link).expect("a link to the frame");
        self.generation += 1;
        let sent = Instant::now();
        self.worker.send(Job::Open {
            path: link.clone(),
            version: None,
            edit: edit.clone(),
            generation: self.generation,
            seed_blend: false,
            turn: 0,
            stance_known: true,
            learned: Vec::new(),
        });
        (sent, link, self.generation)
    }

    fn draw(&self, what: Draws) {
        self.draws.store(what as u8, Ordering::Release);
    }

    /// The frames drawn since the last take, each with the stage it
    /// began in.
    fn frames(&self, marks: &[(Instant, &'static str)]) -> Vec<(f64, f64, f64, &'static str)> {
        let frames = std::mem::take(&mut self.shared.lock().expect("the window").frames);
        frames
            .iter()
            .map(|f| {
                let stage = if f.landed {
                    "the window takes the picture"
                } else {
                    stage_at(marks, f.at)
                };
                (f.late, f.call, f.done, stage)
            })
            .collect()
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(path), mode) = (args.next(), args.next().unwrap_or_else(|| "open".into())) else {
        eprintln!("usage: smooth <frame> [open|drag|quiet]");
        std::process::exit(2);
    };
    let path = PathBuf::from(path);
    let runs: usize = env_or("SMOOTH_RUNS", 3);
    let paces: Vec<String> = std::env::var("SMOOTH_PACES")
        .unwrap_or_else(|_| "off".into())
        .split(';')
        .map(str::to_string)
        .collect();
    let cas: Vec<bool> = match std::env::var("SMOOTH_CA").as_deref() {
        Ok("0") => vec![false],
        Ok("both") => vec![true, false],
        _ => vec![true],
    };
    let out = std::env::var_os("SMOOTH_OUT").map(PathBuf::from);
    if let Some(dir) = &out {
        std::fs::create_dir_all(dir).expect("the folder for the frames' lines");
    }
    let links = std::env::temp_dir().join(format!("greycard-smooth-{}", std::process::id()));
    std::fs::create_dir_all(&links).expect("a scratch folder");

    let own = Context::own().expect("a device");
    let (device, queue) = (own.device().clone(), own.queue().clone());
    let ctx = Context::from_device(&device, &queue).expect("a context");
    let pace = ctx.stage_pace();
    println!(
        "{} on {}; a {}x{} view; load {}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        own.name(),
        VIEW.0,
        VIEW.1,
        load()
    );

    let (tx, landed) = channel();
    let tx = Mutex::new(tx);
    let worker = Arc::new(Worker::batched(move |o| {
        if let Outcome::Failed { message, .. } = &o {
            eprintln!("the worker failed: {message}");
            std::process::exit(1);
        }
        if let Outcome::Developed {
            generation,
            image,
            guide,
            settles,
            ..
        } = o
        {
            let _ = tx.lock().expect("the channel").send(Landed {
                at: Instant::now(),
                generation,
                settles,
                image,
                guide,
            });
        }
    }));
    worker.set_context(ctx);

    // The camera's picture, and the frame's size from a first open
    // that warms the pipelines and is not counted.
    let shared: Arc<Mutex<Window>> = Arc::default();
    let preview = greycard_core::decode::preview_path(&path)
        .ok()
        .flatten()
        .map(|(rgb, _)| {
            let (w, h) = (rgb.width(), rgb.height());
            let rgba: Vec<u8> = rgb.pixels().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            (w, h, rgba)
        });
    match &preview {
        Some((w, h, _)) => println!("the camera's picture is {w}x{h}"),
        None => {
            println!("no camera's picture in the file: the window draws nothing until the develop")
        }
    }
    let draws = Arc::new(AtomicU8::new(Draws::Nothing as u8));
    let tell = Arc::new(AtomicBool::new(true));
    let mut bench = Bench {
        worker: worker.clone(),
        landed,
        shared: shared.clone(),
        draws: draws.clone(),
        generation: 0,
        links: links.clone(),
        opens: 0,
    };
    let base = Edit::default();
    let (_, _, g) = bench.open(&path, &base);
    let full = {
        let l = bench
            .landed
            .recv_timeout(Duration::from_secs(300))
            .expect("the first develop");
        assert_eq!(l.generation, g);
        let size = (l.image.width() as f32, l.image.height() as f32);
        if l.settles {
            bench.settled(g);
        }
        size
    };
    println!("the developed picture is {}x{}", full.0, full.1);
    shared.lock().expect("the window").next = None;
    shared.lock().expect("the window").preview = preview;
    let window_thread = {
        let (device, queue, worker, shared, draws, tell) = (
            device.clone(),
            queue.clone(),
            worker.clone(),
            shared.clone(),
            draws.clone(),
            tell.clone(),
        );
        std::thread::spawn(move || window(device, queue, worker, shared, draws, tell, full))
    };
    probe::record_marks(true);

    for &ca in &cas {
        let mut edit = base.clone();
        edit.lens.measured_ca = ca;
        let mut cases: Vec<(String, Vec<Run>)> = paces
            .iter()
            .map(|p| {
                (
                    format!("{mode}, CA {}, pace {p}", if ca { "on" } else { "off" }),
                    Vec::new(),
                )
            })
            .collect();
        for _ in 0..runs {
            for (p, name) in paces.iter().enumerate() {
                pace.set(pacing_named(name));
                let run = match mode.as_str() {
                    "quiet" => open_run(&mut bench, &path, &edit, false),
                    "drag" => drag_run(&mut bench, &path, &edit),
                    _ => open_run(&mut bench, &path, &edit, true),
                };
                cases[p].1.push(run);
            }
        }
        for (name, runs) in &cases {
            report(name, runs, out.as_deref());
        }
    }
    bench.draw(Draws::Stop);
    let _ = window_thread.join();
    worker.stop();
    let _ = std::fs::remove_dir_all(&links);
}

/// One open, the window drawing the camera's picture through it or
/// not at all.
fn open_run(bench: &mut Bench, path: &Path, edit: &Edit, drawing: bool) -> Run {
    bench.shared.lock().expect("the window").reset = true;
    if drawing {
        bench.draw(Draws::Drawing);
        // The window at rest on the camera's picture first.
        std::thread::sleep(Duration::from_millis(400));
    }
    let _ = bench.frames(&[]);
    let _ = probe::take_marks();
    probe::mark("before the open");
    let (sent, _, g) = bench.open(path, edit);
    let (first, last) = bench.settled(g);
    probe::mark("at rest");
    if drawing {
        std::thread::sleep(Duration::from_millis(300));
    }
    bench.draw(Draws::Nothing);
    std::thread::sleep(Duration::from_millis(50));
    let marks = probe::take_marks();
    Run {
        first: first.duration_since(sent).as_secs_f64(),
        settled: last.duration_since(sent).as_secs_f64(),
        stages: stages_of(&marks, last)
            .into_iter()
            .filter(|(n, _)| !matches!(*n, "before the open" | "at rest"))
            .collect(),
        frames: bench.frames(&marks),
    }
}

/// A slider dragged over the open frame: forty develops a twentieth of
/// a second apart with the local contrast, the dehaze and a lens
/// correction on, the window drawing the develop's picture.
fn drag_run(bench: &mut Bench, path: &Path, edit: &Edit) -> Run {
    let lens = std::env::var("SMOOTH_DRAG").is_ok_and(|v| v == "lens");
    let at = |k: usize| {
        let mut e = edit.clone();
        e.detail.clarity = 0.3;
        e.detail.texture = 0.2;
        e.detail.dehaze = 0.3;
        e.lens.manual = -0.05;
        if lens {
            e.lens.manual -= 0.002 * k as f32;
        } else {
            e.detail.clarity += 0.01 * k as f32;
        }
        e
    };
    bench.shared.lock().expect("the window").reset = true;
    let (_, link, g) = bench.open(path, &at(0));
    bench.settled(g);
    bench.draw(Draws::Drawing);
    std::thread::sleep(Duration::from_millis(400));
    let _ = bench.frames(&[]);
    let _ = probe::take_marks();
    probe::mark("before the drag");
    let sent = Instant::now();
    let mut first = None;
    for k in 1..=40 {
        bench.generation += 1;
        bench.worker.send(Job::Develop {
            edit: at(k),
            generation: bench.generation,
            turn: 0,
            of: Some((link.clone(), None)),
        });
        let until = Instant::now() + Duration::from_millis(50);
        // The pictures that land meanwhile go to the window.
        while let Ok(l) = bench
            .landed
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            first.get_or_insert(l.at);
            bench.shared.lock().expect("the window").next = Some((l.image, l.guide));
        }
    }
    let (f, last) = bench.settled(bench.generation);
    let first = first.unwrap_or(f);
    probe::mark("at rest");
    std::thread::sleep(Duration::from_millis(300));
    bench.draw(Draws::Nothing);
    std::thread::sleep(Duration::from_millis(50));
    let marks = probe::take_marks();
    Run {
        first: first.duration_since(sent).as_secs_f64(),
        settled: last.duration_since(sent).as_secs_f64(),
        stages: stages_of(&marks, last)
            .into_iter()
            .filter(|(n, _)| !matches!(*n, "before the drag" | "at rest"))
            .collect(),
        frames: bench.frames(&marks),
    }
}
