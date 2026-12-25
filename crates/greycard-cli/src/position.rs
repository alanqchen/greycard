//! `greycard position`: a frame's position put on by hand (§759), the
//! one a map would give it, taken off, or the camera's again. Written
//! to the sidecar as the window's Location tool writes it, so the
//! window, an XMP beside the frame and the next export all have it.

use std::path::PathBuf;

use anyhow::Result;
use greycard_edit::meta::{Change, Place};

/// What to do to each file's position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Asked {
    Set(greycard_core::geo::Gps),
    Remove,
    Camera,
    /// None of them: say each file's.
    Show,
}

/// `--set` as typed: a point in any form `geo::parse` reads, an
/// altitude in metres after a third comma (`47.6553, -122.3035, 56`).
pub(crate) fn parse_set(text: &str) -> Result<greycard_core::geo::Gps> {
    let bad = || anyhow::anyhow!("--set: {text:?} is no position (try \"47.6553, -122.3035\")");
    let parts: Vec<&str> = text.split(',').collect();
    let (point, alt) = match parts.as_slice() {
        [a, b, c] if c.trim().parse::<f64>().is_ok() => (
            format!("{a},{b}"),
            Some(c.trim().parse::<f64>().map_err(|_| bad())?),
        ),
        _ => (text.to_string(), None),
    };
    let at = greycard_core::geo::parse(&point).ok_or_else(bad)?;
    greycard_core::geo::Gps::new(at.lat, at.lon, alt).ok_or_else(bad)
}

pub(crate) fn run(files: &[PathBuf], asked: Asked) -> Result<()> {
    if files.is_empty() {
        anyhow::bail!("position wants files");
    }
    let store = greycard_edit::preset::Store::user();
    let fresh = greycard_engine::settings::Shared::load().fresh(store.as_ref());
    for file in files {
        let mut sidecar = crate::presets::sidecar_for(file, &fresh)?;
        let change = match asked {
            Asked::Show => {
                println!("{:<13} {}", words(sidecar.meta.position), file.display());
                continue;
            }
            Asked::Set(at) => Change::Position(Some(at.into())),
            Asked::Remove => Change::Position(None),
            Asked::Camera => Change::CameraPosition,
        };
        if let Err(e) = sidecar.writable() {
            anyhow::bail!("{}: {e}, so its position was not changed", file.display());
        }
        if change.apply(&mut sidecar.meta) {
            crate::presets::write_back(&mut sidecar, file)?;
            println!("{:<13} {}", words(sidecar.meta.position), file.display());
        } else {
            println!("unchanged     {}", file.display());
        }
    }
    Ok(())
}

/// A position as the command prints it.
fn words(p: Option<Place>) -> String {
    match p {
        None => "camera's".into(),
        Some(Place::Withheld) => "removed".into(),
        Some(Place::At(g)) => match g.alt() {
            Some(a) => format!("{:.5},{:.5},{a:.0}m", g.lat(), g.lon()),
            None => format!("{:.5},{:.5}", g.lat(), g.lon()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_is_typed_as_the_window_takes_it() {
        let at = parse_set("47.6553, -122.3035").unwrap();
        assert!((at.lat - 47.6553).abs() < 1e-9 && at.alt.is_none());
        let at = parse_set("47.6553,-122.3035,56").unwrap();
        assert_eq!(at.alt, Some(56.0));
        let at = parse_set("47 39 19 N, 122 18 13 W").unwrap();
        assert!((at.lon + 122.3036).abs() < 1e-3);
        assert!(parse_set("somewhere").is_err());
        assert!(parse_set("91, 0").is_err());
    }

    #[test]
    fn a_sidecar_takes_a_position_and_gives_it_back() {
        let dir =
            std::env::temp_dir().join(format!("greycard-cli-position-{}", std::process::id()));
        greycard_core::testing::remove_dir_retry(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.jpg");
        image::RgbImage::new(4, 4).save(&file).unwrap();
        let files = vec![file.clone()];
        let read = || {
            greycard_edit::Sidecar::load_as_file(&file)
                .unwrap()
                .and_then(|s| s.meta.position)
        };
        let at = parse_set("47.6553, -122.3035, 56").unwrap();
        run(&files, Asked::Set(at)).unwrap();
        assert_eq!(read(), Some(Place::At(at.into())));
        run(&files, Asked::Remove).unwrap();
        assert_eq!(read(), Some(Place::Withheld));
        run(&files, Asked::Camera).unwrap();
        assert_eq!(read(), None);
        run(&files, Asked::Show).unwrap();
        greycard_core::testing::remove_dir_retry(&dir);
    }
}
