//! Positions as people type them, and the lasso's point-in-polygon.

use crate::Gps;

/// A position typed by hand: two numbers, latitude then longitude, each
/// either decimal degrees or degrees, minutes and seconds, signed or
/// with a hemisphere letter after (or before) it. These all read as
/// the same place:
///
/// ```text
/// 47.6553, -122.3035
/// 47.6553 N 122.3035 W
/// 47°39′19.08″N 122°18′12.6″W
/// 47 39 19.08 N, 122 18 12.6 W
/// N 47 39.318, W 122 18.21
/// ```
///
/// `None` for anything else, or a position off the earth.
pub fn parse(text: &str) -> Option<Gps> {
    let tokens = tokens(text);
    let (lat, rest) = coordinate(&tokens, ['N', 'S'])?;
    let (lon, rest) = coordinate(rest, ['E', 'W'])?;
    if !rest.is_empty() {
        return None;
    }
    Gps::new(lat, lon, None)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Number(f64),
    Letter(char),
}

/// Numbers and hemisphere letters; degree, minute and second marks,
/// commas and spaces only separate them.
fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut number = String::new();
    let flush = |number: &mut String, out: &mut Vec<Token>| {
        if !number.is_empty() {
            // A lone sign or point reads as nothing, which fails later.
            if let Ok(v) = number.parse::<f64>() {
                out.push(Token::Number(v));
            } else {
                out.push(Token::Letter('?'));
            }
            number.clear();
        }
    };
    for c in text.chars() {
        match c {
            '0'..='9' | '.' => number.push(c),
            '-' | '+' if number.is_empty() => number.push(c),
            'N' | 'S' | 'E' | 'W' | 'n' | 's' | 'e' | 'w' => {
                flush(&mut number, &mut out);
                out.push(Token::Letter(c.to_ascii_uppercase()));
            }
            ',' | ';' | ' ' | '\t' | '°' | '\'' | '"' | '′' | '″' | '’' | '”' => {
                flush(&mut number, &mut out);
            }
            _ => {
                flush(&mut number, &mut out);
                out.push(Token::Letter('?'));
            }
        }
    }
    flush(&mut number, &mut out);
    out
}

/// One coordinate from the front of `tokens`, and the tokens after it.
///
/// Where no hemisphere letter is typed anywhere, a coordinate is one
/// signed decimal. Otherwise it is one to three numbers (degrees, then
/// minutes and seconds) with its hemisphere letter before or after
/// them, and no sign.
fn coordinate(tokens: &[Token], hemis: [char; 2]) -> Option<(f64, &[Token])> {
    let lettered = tokens.iter().any(|t| matches!(t, Token::Letter(_)));
    if !lettered {
        let Some(Token::Number(v)) = tokens.first() else {
            return None;
        };
        return Some((*v, &tokens[1..]));
    }
    let mut at = 0;
    let mut letter = None;
    if let Some(Token::Letter(c)) = tokens.first() {
        letter = Some(*c);
        at = 1;
    }
    let mut parts = Vec::new();
    while parts.len() < 3
        && let Some(Token::Number(v)) = tokens.get(at)
    {
        parts.push(*v);
        at += 1;
    }
    if letter.is_none()
        && let Some(Token::Letter(c)) = tokens.get(at)
    {
        letter = Some(*c);
        at += 1;
    }
    let negative = match letter? {
        c if c == hemis[0] => false,
        c if c == hemis[1] => true,
        _ => return None,
    };
    let (&degrees, rest) = parts.split_first()?;
    if degrees < 0.0 || (!rest.is_empty() && degrees.fract() != 0.0) {
        return None;
    }
    let mut value = degrees;
    let mut scale = 60.0;
    for (i, &p) in rest.iter().enumerate() {
        // Only the last part may have a fraction: 39.318′ but not
        // 39.5′ 18″.
        if !(0.0..60.0).contains(&p) || (i + 1 < rest.len() && p.fract() != 0.0) {
            return None;
        }
        value += p / scale;
        scale *= 60.0;
    }
    Some((if negative { -value } else { value }, &tokens[at..]))
}

/// Whether `point` is inside the polygon `ring` (closed or not), by the
/// even-odd rule: what a lasso drawn on the screen takes in.
pub fn inside(point: (f32, f32), ring: &[(f32, f32)]) -> bool {
    let (x, y) = point;
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let (xi, yi) = ring[i];
        let (xj, yj) = ring[(i + n - 1) % n];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(text: &str, lat: f64, lon: f64) {
        let g = parse(text).unwrap_or_else(|| panic!("{text:?} reads"));
        assert!(
            (g.lat - lat).abs() < 1e-5 && (g.lon - lon).abs() < 1e-5,
            "{text:?}: {g:?}"
        );
    }

    #[test]
    fn the_ways_a_position_is_typed() {
        close("47.6553, -122.3035", 47.6553, -122.3035);
        close("47.6553 -122.3035", 47.6553, -122.3035);
        close("47.6553 N 122.3035 W", 47.6553, -122.3035);
        close("47°39′19.08″N 122°18′12.6″W", 47.6553, -122.3035);
        close("47 39 19.08 N, 122 18 12.6 W", 47.6553, -122.3035);
        close("N 47 39.318, W 122 18.21", 47.6553, -122.3035);
        close("33°51'S 151°12'E", -33.85, 151.2);
        close("-33.85,151.2", -33.85, 151.2);
    }

    #[test]
    fn what_is_not_a_position() {
        for text in [
            "",
            "47.6553",
            "Seattle",
            "91, 0",
            "0, 181",
            "47 N 122 N",
            "-47 S, 122 E",
            "47 61 0 N, 122 W",
            "47.5 30 N, 122 W",
            "1, 2, 3",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_lasso_takes_in_what_it_rings() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(inside((5.0, 5.0), &square));
        assert!(!inside((15.0, 5.0), &square));
        // A bow tie: the crossing's two lobes are in, the gaps out.
        let bow = [(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)];
        assert!(inside((2.0, 5.0), &bow));
        assert!(!inside((5.0, 2.0), &bow));
        assert!(!inside((1.0, 1.0), &[]));
    }
}
