const STEPS: u16 = 128;

/// Sample a monotone timing curve once at compile time. Uniform steps in the
/// curve parameter keep samples close together near steep endpoints.
pub struct CubicBezier([(f32, f32); STEPS as usize + 1]);

impl CubicBezier {
    #[must_use]
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        let mut points = [(0.0, 0.0); STEPS as usize + 1];
        let mut index = 0_u16;
        while index <= STEPS {
            let t = index as f32 / STEPS as f32;
            let first = 3.0 * (1.0 - t) * (1.0 - t) * t;
            let second = 3.0 * (1.0 - t) * t * t;
            let end = t * t * t;
            points[index as usize] = (
                first * x1 + second * x2 + end,
                first * y1 + second * y2 + end,
            );
            index += 1;
        }
        Self(points)
    }

    #[must_use]
    pub fn sample(&self, x: f32) -> f32 {
        if x.is_nan() || x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let i = self.0.partition_point(|&(px, _)| px < x);
        let (x0, y0) = self.0[i - 1];
        let (x1, y1) = self.0[i];
        y0 + (y1 - y0) * ((x - x0) / (x1 - x0))
    }
}
