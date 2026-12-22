//! A switch that takes time: where it is between off (0) and on (1).

/// Turned part-way it goes back from where it was, at the same pace.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ramp {
    pub on: bool,
    since: f64,
    from: f64,
}

impl Ramp {
    /// At rest.
    pub fn new(on: bool) -> Self {
        Self {
            on,
            since: f64::NEG_INFINITY,
            from: f64::from(u8::from(on)),
        }
    }

    fn left(&self) -> f64 {
        (f64::from(u8::from(self.on)) - self.from).abs()
    }

    /// 0..1, not eased.
    pub fn at(&self, now: f64, ms: f64) -> f64 {
        let to = f64::from(u8::from(self.on));
        let len = ms * self.left();
        if len <= 0.0 || now >= self.since + len {
            return to;
        }
        self.from + (to - self.from) * ((now - self.since) / len).clamp(0.0, 1.0)
    }

    pub fn turn(&mut self, on: bool, now: f64, ms: f64) {
        if on != self.on {
            *self = Self {
                on,
                since: now,
                from: self.at(now, ms),
            };
        }
    }

    pub fn moving(&self, now: f64, ms: f64) -> bool {
        self.left() > 0.0 && now < self.since + ms * self.left()
    }
}
