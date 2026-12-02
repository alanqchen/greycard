//! The learned masks' encoders and decoders, timed, and an embedding
//! kept on disk against one made again: an ignored measurement. Set
//! `GREYCARD_MODELS` to a store root holding `sam2.1-hiera-small-fp32`
//! and `sam3-fp16-top16-1` (a scratch root whose model folders link to
//! the real ones: a load writes its provider record into the root),
//! and `GREYCARD_EMBED_DIR` to a scratch folder for the files. Built
//! optimized (`--release`) for the times.

use std::path::PathBuf;
use std::time::Instant;

use greycard_ai::embeddings::Embeddings;
use greycard_ai::sam::{Embedding, SamDecoder};
use greycard_ai::sam3::{Encoding, Sam3Decoder};
use greycard_ai::{Presets, Prompt, Provider, Rgb8, Sam, Sam3, Store};

fn store() -> Option<Store> {
    let store = std::env::var_os("GREYCARD_MODELS").map(Store::at);
    if store.is_none() {
        eprintln!("skipped: GREYCARD_MODELS is not set");
    }
    store
}

fn kept() -> Embeddings {
    Embeddings::at(
        std::env::var_os("GREYCARD_EMBED_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("greycard-embedding-speed")),
    )
}

fn load() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn ms<T>(f: impl FnOnce() -> T) -> (T, f64) {
    let started = Instant::now();
    let out = f();
    (out, started.elapsed().as_secs_f64() * 1e3)
}

fn spread(times: &[f64]) -> String {
    let min = times.iter().copied().fold(f64::INFINITY, f64::min);
    let max = times.iter().copied().fold(0.0, f64::max);
    let each: Vec<String> = times.iter().map(|t| format!("{t:.0}")).collect();
    format!(
        "min {min:.1} ms, max {max:.1} ms (n {}: {})",
        times.len(),
        each.join(", ")
    )
}

/// The picture the models are given: the editor's preview size, 2048
/// on the long side, a lit disc on a gradient. The encoders' time does
/// not follow the picture.
fn preview() -> Rgb8 {
    if let Some(path) = std::env::var_os("GREYCARD_EMBED_PICTURE") {
        let rgb = image::open(&path).expect("the picture").to_rgb8();
        return Rgb8::new(rgb.width() as usize, rgb.height() as usize, rgb.into_raw());
    }
    let (w, h) = (2048usize, 1536usize);
    let mut data = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 - 1000.0).hypot(y as f32 - 700.0)) / 400.0;
            let v = if d < 1.0 {
                220
            } else {
                (40 + x * 60 / w) as u8
            };
            data.extend([v, (v as f32 * 0.8) as u8, 255 - v]);
        }
    }
    Rgb8::new(w, h, data)
}

const RUNS: usize = 3;

/// SAM 2.1 (the Object mask): the sessions' build, the encoder, the
/// decoder a prompt, the embedding's size; then a prompt after a
/// restart as it is today (both sessions, the encoder run, the
/// decoder) against one with the embedding read from disk (the
/// decoder's session alone, the file, the decoder).
#[test]
#[ignore]
fn sam_s_embedding_kept_on_disk_timed() {
    let Some(store) = store() else { return };
    let providers = Provider::available();
    let picture = preview();
    let kept = kept();
    let print = 0x5a11_0000_0000_0001u64;
    let click = [Prompt::Point {
        x: 0.49,
        y: 0.46,
        positive: true,
    }];
    let boxed = [Prompt::Box {
        x0: 0.25,
        y0: 0.15,
        x1: 0.75,
        y1: 0.8,
    }];
    // One prompt in a process of its own (`GREYCARD_EMBED_ONLY`), as
    // after a restart: `today` loads both sessions and embeds, `disk`
    // loads the decoder and reads the embedding a run before wrote.
    match std::env::var("GREYCARD_EMBED_ONLY").as_deref() {
        Ok("today") => {
            let started = Instant::now();
            let mut sam = Sam::load(&store, &providers).expect("SAM loads");
            let embedding = sam.embed(&picture).expect("embeds");
            sam.decode(&embedding, &click).expect("decodes");
            let t = started.elapsed().as_secs_f64() * 1e3;
            eprintln!(
                "MASK16 sam2.1 own process, today: {t:.0} ms; load {}",
                load()
            );
            return;
        }
        Ok("disk") => {
            let started = Instant::now();
            let mut dec = SamDecoder::load(&store, &providers).expect("the decoder loads");
            let bytes = kept
                .read(&greycard_ai::registry::SAM, print)
                .expect("the embedding kept");
            let embedding = Embedding::from_bytes(&bytes).expect("an embedding");
            dec.decode(&embedding, &click).expect("decodes");
            let t = started.elapsed().as_secs_f64() * 1e3;
            eprintln!(
                "MASK16 sam2.1 own process, from disk: {t:.0} ms; load {}",
                load()
            );
            return;
        }
        _ => {}
    }
    // Today: each run a new pair of sessions.
    let (mut loads, mut embeds, mut firsts, mut today) = (vec![], vec![], vec![], vec![]);
    let mut decodes = Vec::new();
    let mut reference = None;
    let mut on = None;
    for run in 0..RUNS {
        let started = Instant::now();
        let (sam, load) = ms(|| Sam::load(&store, &providers).expect("SAM loads"));
        let mut sam = sam;
        on = Some(sam.providers());
        let (embedding, embed) = ms(|| sam.embed(&picture).expect("embeds"));
        let ((mask, _), first) = ms(|| sam.decode(&embedding, &click).expect("decodes"));
        today.push(started.elapsed().as_secs_f64() * 1e3);
        loads.push(load);
        embeds.push(embed);
        firsts.push(first);
        // Further prompts on the kept embedding: what a second click
        // costs in a session today.
        for k in 0..5 {
            let prompts = if k % 2 == 0 { &boxed[..] } else { &click[..] };
            decodes.push(ms(|| sam.decode(&embedding, prompts).expect("decodes")).1);
        }
        if run == 0 {
            let (path, write) =
                ms(|| kept.write(&greycard_ai::registry::SAM, print, &embedding.to_bytes()));
            let path = path.expect("written");
            eprintln!(
                "MASK16 sam2.1 embedding: {} bytes in memory, {} bytes on disk, written in \
                 {write:.1} ms",
                embedding.bytes(),
                std::fs::metadata(&path).map_or(0, |m| m.len())
            );
            reference = Some(mask);
        }
    }
    // After a restart with the embedding on disk: the decoder alone.
    let (mut dec_loads, mut reads, mut dec_firsts, mut restart) = (vec![], vec![], vec![], vec![]);
    let mut same = true;
    for _ in 0..RUNS {
        let started = Instant::now();
        let (dec, load) = ms(|| SamDecoder::load(&store, &providers).expect("the decoder loads"));
        let mut dec = dec;
        let (embedding, read) = ms(|| {
            Embedding::from_bytes(
                &kept
                    .read(&greycard_ai::registry::SAM, print)
                    .expect("the embedding kept"),
            )
            .expect("an embedding")
        });
        let ((mask, _), first) = ms(|| dec.decode(&embedding, &click).expect("decodes"));
        restart.push(started.elapsed().as_secs_f64() * 1e3);
        dec_loads.push(load);
        reads.push(read);
        dec_firsts.push(first);
        same &= Some(&mask) == reference.as_ref();
    }
    eprintln!(
        "MASK16 sam2.1 on {on:?}, picture {}x{}\n  both sessions built: {}\n  encoder run: {}\n  \
         first decode (one click): {}\n  a further prompt on the kept embedding: {}\n  TODAY, \
         first prompt after a restart (sessions + encoder + decode): {}\n  decoder's session \
         alone: {}\n  embedding read from disk: {}\n  first decode on it: {}\n  FROM DISK, first \
         prompt after a restart (decoder's session + read + decode): {}\n  the mask from the \
         embedding read back is the one made in memory: {same}\n  load {}",
        picture.width,
        picture.height,
        spread(&loads),
        spread(&embeds),
        spread(&firsts),
        spread(&decodes),
        spread(&today),
        spread(&dec_loads),
        spread(&reads),
        spread(&dec_firsts),
        spread(&restart),
        load(),
    );
}

/// SAM 3 (the People mask): as SAM 2.1's, a phrase in a prompt's
/// place, on the preview's encoding.
#[test]
#[ignore]
fn sam3_s_encoding_kept_on_disk_timed() {
    let Some(store) = store() else { return };
    let providers = Provider::available();
    let picture = preview();
    let kept = kept();
    let print = 0x5a33_0000_0000_0001u64;
    let presets = Presets::of(&store).expect("the phrase table");
    let person = presets.get(greycard_ai::sam3::PERSON).expect("person");
    let face = presets.get(greycard_ai::sam3::FACE).expect("face");
    match std::env::var("GREYCARD_EMBED_ONLY").as_deref() {
        Ok("today") => {
            let started = Instant::now();
            let mut sam = Sam3::load(&store, &providers).expect("SAM 3 loads");
            let encoding = sam.encode(&picture).expect("encodes");
            sam.decode(&encoding, person).expect("decodes");
            let t = started.elapsed().as_secs_f64() * 1e3;
            eprintln!("MASK16 sam3 own process, today: {t:.0} ms; load {}", load());
            return;
        }
        Ok("disk") => {
            let started = Instant::now();
            let mut dec = Sam3Decoder::load(&store, &providers).expect("the decoder loads");
            let bytes = kept
                .read(&greycard_ai::registry::SAM3, print)
                .expect("the encoding kept");
            let encoding = Encoding::from_bytes(&bytes)
                .expect("tensors")
                .expect("an encoding");
            dec.decode(&encoding, person).expect("decodes");
            let t = started.elapsed().as_secs_f64() * 1e3;
            eprintln!(
                "MASK16 sam3 own process, from disk: {t:.0} ms; load {}",
                load()
            );
            return;
        }
        _ => {}
    }
    let (mut loads, mut encodes, mut firsts, mut today) = (vec![], vec![], vec![], vec![]);
    let mut decodes = Vec::new();
    let mut reference = None;
    let mut on = None;
    for run in 0..RUNS {
        let started = Instant::now();
        let (sam, load) = ms(|| Sam3::load(&store, &providers).expect("SAM 3 loads"));
        let mut sam = sam;
        on = Some(sam.providers());
        let (encoding, encode) = ms(|| sam.encode(&picture).expect("encodes"));
        let (found, first) = ms(|| sam.decode(&encoding, person).expect("decodes"));
        today.push(started.elapsed().as_secs_f64() * 1e3);
        loads.push(load);
        encodes.push(encode);
        firsts.push(first);
        for k in 0..4 {
            let phrase = if k % 2 == 0 { face } else { person };
            decodes.push(ms(|| sam.decode(&encoding, phrase).expect("decodes")).1);
        }
        if run == 0 {
            let floats = encoding.to_bytes().expect("the maps");
            let (path, write) = ms(|| kept.write(&greycard_ai::registry::SAM3, print, &floats));
            let path = path.expect("written");
            eprintln!(
                "MASK16 sam3 encoding: {} bytes in memory, {} bytes on disk, written in \
                 {write:.1} ms",
                encoding.bytes(),
                std::fs::metadata(&path).map_or(0, |m| m.len())
            );
            reference = Some(found);
        }
    }
    let (mut dec_loads, mut reads, mut dec_firsts, mut restart) = (vec![], vec![], vec![], vec![]);
    let mut same = true;
    for _ in 0..RUNS {
        let started = Instant::now();
        let (dec, load) = ms(|| Sam3Decoder::load(&store, &providers).expect("the decoder loads"));
        let mut dec = dec;
        let (encoding, read) = ms(|| {
            Encoding::from_bytes(
                &kept
                    .read(&greycard_ai::registry::SAM3, print)
                    .expect("the encoding kept"),
            )
            .expect("tensors")
            .expect("an encoding")
        });
        let (found, first) = ms(|| dec.decode(&encoding, person).expect("decodes"));
        restart.push(started.elapsed().as_secs_f64() * 1e3);
        dec_loads.push(load);
        reads.push(read);
        dec_firsts.push(first);
        same &= Some(&found) == reference.as_ref();
    }
    eprintln!(
        "MASK16 sam3 on {on:?}, picture {}x{}\n  both sessions built: {}\n  encoder run: {}\n  \
         first decode (one phrase): {}\n  a further phrase on the kept encoding: {}\n  TODAY, \
         first phrase after a restart (sessions + encoder + decode): {}\n  decoder's session \
         alone: {}\n  encoding read from disk: {}\n  first decode on it: {}\n  FROM DISK, first \
         phrase after a restart (decoder's session + read + decode): {}\n  what the phrase found \
         on the encoding read back is what it found in memory: {same}\n  load {}",
        picture.width,
        picture.height,
        spread(&loads),
        spread(&encodes),
        spread(&firsts),
        spread(&decodes),
        spread(&today),
        spread(&dec_loads),
        spread(&reads),
        spread(&dec_firsts),
        spread(&restart),
        load(),
    );
}
