//! Numbers of path data, written a thousand times a frame: what
//! `{v:.2}` writes, without what makes that exact for any number at all.

use std::fmt::Write as _;

/// `v` with `places` decimals, as `format!` rounds and prints it.
pub(crate) fn number(d: &mut String, v: f64, places: u32) {
    let scaled = v.abs() * f64::from(10_u32.pow(places));
    let (whole, part) = (scaled.floor(), scaled.fract());
    // Near a half the product may be on the other side of it than `v` is.
    if scaled.is_nan() || scaled >= 1e12 || (part - 0.5).abs() < 1e-3 {
        let _ = write!(d, "{v:.*}", places as usize);
        return;
    }
    let mut n = whole as u64 + u64::from(part > 0.5);
    let mut text = [0_u8; 20];
    let mut at = text.len();
    let mut written = 0;
    while n > 0 || written <= places {
        if written == places && places > 0 {
            at -= 1;
            text[at] = b'.';
        }
        at -= 1;
        text[at] = b'0' + (n % 10) as u8;
        n /= 10;
        written += 1;
    }
    if v.is_sign_negative() {
        d.push('-');
    }
    d.push_str(std::str::from_utf8(&text[at..]).unwrap_or_default());
}

/// `M 1.00 2.00 `: a command with a point, and a space after it.
pub(crate) fn point(d: &mut String, command: char, (x, y): (f64, f64), places: u32) {
    d.push(command);
    d.push(' ');
    number(d, x, places);
    d.push(' ');
    number(d, y, places);
    d.push(' ');
}

#[cfg(test)]
mod tests {
    use super::number;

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
            }
        }
    }
}
