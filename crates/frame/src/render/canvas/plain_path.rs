//! Path data as a plot writes it, read back: thousands of points with every
//! reading of a meter, and nothing in them but lines to plain decimals.

use kurbo::{BezPath, PathEl, Point};

/// What [`BezPath::from_svg`] makes of `d`, bit for bit, where `d` is only
/// moves, lines and closings to plain decimals. None for anything else: that
/// takes the full reader.
pub(super) fn plain_path(d: &str) -> Option<BezPath> {
    let mut rest = d.as_bytes();
    // `L 1.00 2.00 ` is as short as a point of a plot gets.
    let mut path = Vec::with_capacity(rest.len() / 12 + 1);
    // Whether a line has somewhere to begin.
    let mut open = false;
    while let [command, after @ ..] = rest {
        rest = match command {
            b'M' | b'L' if open || *command == b'M' => {
                let (x, after) = decimal(after)?;
                let (y, after) = decimal(after)?;
                let to = Point::new(x, y);
                path.push(match command {
                    b'M' => PathEl::MoveTo(to),
                    _ => PathEl::LineTo(to),
                });
                open = true;
                after
            }
            b'Z' if open => {
                path.push(PathEl::ClosePath);
                open = false;
                after
            }
            b' ' => after,
            _ => return None,
        };
    }
    Some(BezPath::from_vec(path))
}

/// The most digits whose number an `f64` holds exactly, and what they are
/// divided by for each decimal: one rounding, so the nearest there is.
const DIGITS: usize = 15;
const DECIMALS: [f64; DIGITS + 1] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

/// The number `text` begins with, and what is after it.
#[inline]
fn decimal(text: &[u8]) -> Option<(f64, &[u8])> {
    let text = text.trim_ascii_start();
    let (negative, text) = match text {
        [b'-', after @ ..] => (true, after),
        _ => (false, text),
    };
    let (mut whole, mut digits, mut point) = (0_u64, 0, None);
    let mut end = text.len();
    for (at, c) in text.iter().enumerate() {
        match c {
            b'0'..=b'9' if digits < DIGITS => {
                whole = whole * 10 + u64::from(c - b'0');
                digits += 1;
            }
            b'0'..=b'9' => return None,
            b'.' if point.is_none() => point = Some(digits),
            _ => {
                end = at;
                break;
            }
        }
    }
    if digits == 0 {
        return None;
    }
    let value = whole as f64 / DECIMALS[digits - point.unwrap_or(digits)];
    Some((if negative { -value } else { value }, &text[end..]))
}

#[cfg(test)]
mod tests {
    use kurbo::{BezPath, PathEl};

    use super::plain_path;
    use crate::motion::runtime::digits::{number, point};

    fn bits(path: &BezPath) -> Vec<(u8, [u64; 2])> {
        let at = |p: &kurbo::Point| [p.x.to_bits(), p.y.to_bits()];
        (path.elements().iter())
            .map(|e| match e {
                PathEl::MoveTo(p) => (0, at(p)),
                PathEl::LineTo(p) => (1, at(p)),
                PathEl::ClosePath => (2, [0; 2]),
                _ => panic!("a curve"),
            })
            .collect()
    }

    #[test]
    fn it_reads_what_a_plot_writes_as_the_full_reader_does() {
        for places in [0, 2, 3] {
            let mut d = String::new();
            let mut x = 0.123_456_789_f64;
            for i in 0..50_000 {
                x = (x * 997.13 + 0.317).fract();
                let v = (x - 0.5) * 10_f64.powi(i % 8);
                let command = if i % 100 == 0 { 'M' } else { 'L' };
                point(&mut d, command, (v, -v * x), places);
                if i % 100 == 99 {
                    d.push_str("Z ");
                }
            }
            let read = plain_path(&d).expect("plain");
            let full = BezPath::from_svg(&d).expect("path data");
            assert!(bits(&read) == bits(&full), "{places} decimals");
        }
    }

    #[test]
    fn it_reads_the_odd_ones_as_the_full_reader_does_or_leaves_them_to_it() {
        let mut long = String::from("M ");
        number(&mut long, 123_456_789_012.25, 3);
        long.push_str(" 0");
        let plain = [
            "",
            "M 0 0",
            "M -0.00 .5 L 5. -7 Z",
            "M 1.5.5L-1-2Z",
            "M 1 2 M 3 4 L 5 6 Z M 7 8 L 9 10",
            "M\n1\t2 L 3 4 ",
            &long,
        ];
        for d in plain {
            let read = plain_path(d).expect(d);
            assert_eq!(bits(&read), bits(&BezPath::from_svg(d).expect(d)), "{d}");
        }
        let others = [
            "L 1 2",
            "M 1",
            "M 1 2 3 4",
            "M 1,2",
            "M 1e2 3",
            "M 1 3e2",
            "M +1 2",
            "m 1 2",
            "M 1 2 H 3",
            "M 1 2 L 3 4 Z L 5 6",
            "M 1 2 L 3 4 Z Z",
            "M 1234567890123456 0",
            "M - 1",
            "M . 1",
        ];
        for d in others {
            assert!(plain_path(d).is_none(), "{d}");
        }
    }
}
