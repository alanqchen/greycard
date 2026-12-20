//! Where a frame was taken: the position a camera's GPS wrote into its
//! EXIF, in signed decimal degrees (WGS 84, as EXIF's GPS directory
//! has it), with the altitude when it said one.

/// A position on the earth: latitude north positive, longitude east
/// positive, altitude in metres above sea level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gps {
    pub lat: f64,
    pub lon: f64,
    pub alt: Option<f64>,
}

impl Gps {
    /// A position, if `lat` and `lon` are on the earth.
    pub fn new(lat: f64, lon: f64, alt: Option<f64>) -> Option<Gps> {
        let on_earth = lat.is_finite()
            && lon.is_finite()
            && (-90.0..=90.0).contains(&lat)
            && (-180.0..=180.0).contains(&lon);
        on_earth.then(|| Gps {
            lat,
            lon,
            alt: alt.filter(|a| a.is_finite()),
        })
    }
}

/// A position as the map takes it.
impl From<crate::exif::Position> for Gps {
    fn from(p: crate::exif::Position) -> Self {
        Gps {
            lat: p.latitude(),
            lon: p.longitude(),
            alt: p.altitude(),
        }
    }
}

/// A position as a person types one, or `None` when it reads as none:
/// signed decimal degrees, `47.6553, -122.3035`; degrees, minutes and
/// seconds with the hemisphere, `47 39 19 N, 122 18 13 W` or
/// `47°39'19"N 122°18'13"W`; or degrees and decimal minutes, as the
/// two halves allow. Latitude first unless the letters say otherwise,
/// as `122.3 W 47.6 N` does. No altitude.
pub fn parse(text: &str) -> Option<Gps> {
    // Each half: its numbers and the hemisphere letter that ends it.
    let mut halves: Vec<(Vec<f64>, Option<char>)> = Vec::new();
    let mut numbers: Vec<f64> = Vec::new();
    let mut word = String::new();
    let end_number = |word: &mut String, numbers: &mut Vec<f64>| -> Option<()> {
        if !word.is_empty() {
            numbers.push(word.parse().ok()?);
            word.clear();
        }
        Some(())
    };
    for c in text.chars() {
        let c = c.to_ascii_uppercase();
        if c.is_ascii_digit()
            || c == '.'
            || (c == '-' && word.is_empty())
            || (c == '+' && word.is_empty())
        {
            word.push(c);
        } else if matches!(c, 'N' | 'S' | 'E' | 'W') {
            end_number(&mut word, &mut numbers)?;
            if numbers.is_empty() {
                return None;
            }
            halves.push((std::mem::take(&mut numbers), Some(c)));
        } else if c == ',' || c == ';' {
            end_number(&mut word, &mut numbers)?;
            if !numbers.is_empty() {
                halves.push((std::mem::take(&mut numbers), None));
            }
        } else if c.is_whitespace() || matches!(c, '°' | '\'' | '"' | '′' | '″' | '’' | '”')
        {
            end_number(&mut word, &mut numbers)?;
        } else {
            return None;
        }
    }
    end_number(&mut word, &mut numbers)?;
    if !numbers.is_empty() {
        // Two bare numbers with no comma between: `47.6 -122.3`.
        if halves.is_empty() && numbers.len() == 2 {
            halves.push((vec![numbers[0]], None));
            halves.push((vec![numbers[1]], None));
        } else {
            halves.push((numbers, None));
        }
    }
    let [a, b] = <[_; 2]>::try_from(halves).ok()?;
    let degrees = |(parts, side): &(Vec<f64>, Option<char>)| -> Option<f64> {
        let (d, m, s) = match parts.as_slice() {
            [d] => (*d, 0.0, 0.0),
            [d, m] => (*d, *m, 0.0),
            [d, m, s] => (*d, *m, *s),
            _ => return None,
        };
        // Minutes and seconds are under 60 and never signed; a sign
        // on the degrees and a hemisphere letter don't go together.
        if !(0.0..60.0).contains(&m) || !(0.0..60.0).contains(&s) {
            return None;
        }
        if side.is_some() && d < 0.0 {
            return None;
        }
        let v = d.abs() + m / 60.0 + s / 3600.0;
        let negative =
            d < 0.0 || d.to_bits() == (-0.0f64).to_bits() || matches!(side, Some('S' | 'W'));
        Some(if negative { -v } else { v })
    };
    let is_lon = |side: &Option<char>| matches!(side, Some('E' | 'W'));
    let is_lat = |side: &Option<char>| matches!(side, Some('N' | 'S'));
    let (lat, lon) = if is_lon(&a.1) || is_lat(&b.1) {
        if is_lon(&b.1) || is_lat(&a.1) {
            return None;
        }
        (&b, &a)
    } else {
        (&a, &b)
    };
    Gps::new(degrees(lat)?, degrees(lon)?, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_position_reads_in_any_usual_form() {
        let near = |text: &str, lat: f64, lon: f64| {
            let at = parse(text).unwrap_or_else(|| panic!("{text}"));
            assert!(
                (at.lat - lat).abs() < 1e-3 && (at.lon - lon).abs() < 1e-3,
                "{text}: {at:?}"
            );
        };
        for text in [
            "47 39 19 N, 122 18 13 W",
            "47°39'19\"N 122°18'13\"W",
            "47.6553, -122.3035",
            "47.6553 -122.3035",
            "47.6553 N 122.3035 W",
            "47 39.318 N, 122 18.21 W",
            "122.3035 W, 47.6553 N",
        ] {
            near(text, 47.6553, -122.3035);
        }
        near("-33.85, 151.2", -33.85, 151.2);
        near("-0 30, 10", -0.5, 10.0);
        for bad in [
            "",
            "47.6",
            "north",
            "91, 10",
            "10, 181",
            "47 61 N, 10 E",
            "47 N, 10 N",
            "-47 S, 10 E",
            "1, 2, 3",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
