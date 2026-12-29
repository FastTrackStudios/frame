//! Numbers of path data, written a thousand times a frame: what
//! `{v:.2}` writes, without what makes that exact for any number at all.

use std::fmt::Write as _;

/// `v` with `places` decimals, as `format!` rounds and prints it.
pub(crate) fn number(d: &mut String, v: f64, places: u32) {
    let mut text = [0_u8; LONGEST];
    match digits(&mut text, LONGEST, v, places) {
        Some(at) => d.push_str(std::str::from_utf8(&text[at..]).unwrap_or_default()),
        None => {
            let _ = write!(d, "{v:.*}", places as usize);
        }
    }
}

/// The most a number that is written here takes.
const LONGEST: usize = 20;

/// `v` written into `text` so that it ends before `end`, and where it
/// begins; none for one that takes more care than this.
#[inline]
fn digits(text: &mut [u8], end: usize, v: f64, places: u32) -> Option<usize> {
    let scale = match places {
        0 => 1.0,
        2 => 100.0,
        3 => 1000.0,
        _ => f64::from(10_u32.pow(places)),
    };
    let scaled = v.abs() * scale;
    // Near a half the product may be on the other side of it than `v` is.
    if scaled.is_nan() || scaled >= 1e12 {
        return None;
    }
    let whole = scaled as u64;
    let part = scaled - whole as f64;
    if (part - 0.5).abs() < 1e-3 {
        return None;
    }
    let mut n = whole + u64::from(part > 0.5);
    let mut at = end;
    for _ in 0..places {
        at -= 1;
        text[at] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    if places > 0 {
        at -= 1;
        text[at] = b'.';
    }
    loop {
        at -= 1;
        text[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if v.is_sign_negative() {
        at -= 1;
        text[at] = b'-';
    }
    Some(at)
}

/// `M 1.00 2.00 `: a command with a point, and a space after it.
pub(crate) fn point(d: &mut String, command: char, (x, y): (f64, f64), places: u32) {
    // Both at once, from the back: a plot is a thousand of these.
    let mut text = [b' '; 2 * LONGEST + 4];
    let end = text.len() - 1;
    let start =
        digits(&mut text, end, y, places).and_then(|at| digits(&mut text, at - 1, x, places));
    if let Some(at) = start {
        text[at - 2] = command as u8;
        d.push_str(std::str::from_utf8(&text[at - 2..]).unwrap_or_default());
        return;
    }
    d.push(command);
    d.push(' ');
    number(d, x, places);
    d.push(' ');
    number(d, y, places);
    d.push(' ');
}

#[cfg(test)]
mod tests {
    use super::{number, point};

    #[test]
    fn it_writes_what_format_writes() {
        let mut values = vec![
            0.0, -0.0, 0.004, -0.004, 0.005, 0.015, 1.0, 9.995, 0.1, 99.999,
        ];
        values.extend([
            1e11,
            1e13,
            -1e300,
            f64::NAN,
            f64::INFINITY,
            0.125,
            2.675,
            1.005,
        ]);
        let mut x = 0.123_456_789_f64;
        for i in 0..200_000 {
            x = (x * 997.13 + 0.317).fract();
            values.push((x - 0.5) * 10_f64.powi(i % 8));
        }
        for v in values {
            for places in [0, 2, 3] {
                let mut s = String::new();
                number(&mut s, v, places);
                assert_eq!(s, format!("{v:.*}", places as usize), "{v:?}");
                let mut s = String::new();
                point(&mut s, 'L', (v, -v), places);
                let p = places as usize;
                assert_eq!(s, format!("L {v:.p$} {:.p$} ", -v), "{v:?}");
            }
        }
    }
}
