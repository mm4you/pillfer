/// Continuous damped harmonic spring with fixed-timestep sub-stepping for Apple-grade motion.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const FIXED_DT: f32 = 1.0 / 240.0;

    pub const fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    pub const fn apple_open(initial: f32) -> Self {
        Self::new(initial, 340.0, 27.0)
    }

    pub const fn apple_close(initial: f32) -> Self {
        Self::new(initial, 420.0, 34.0)
    }

    pub const fn metaball(initial: f32) -> Self {
        Self::new(initial, 260.0, 22.0)
    }

    pub const fn morph(initial: f32) -> Self {
        Self::new(initial, 300.0, 30.0)
    }

    pub fn set_preset(&mut self, stiffness: f32, damping: f32) {
        self.stiffness = stiffness;
        self.damping = damping;
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    /// Sub-stepped semi-implicit Euler integration at 240 Hz.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut remaining = dt.clamp(0.0, 0.05);
        while remaining > 0.0 {
            let h = remaining.min(Self::FIXED_DT);
            let accel = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            remaining -= h;
        }
        if self.is_settled(0.08) {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }

    pub fn is_settled(&self, eps: f32) -> bool {
        (self.value - self.target).abs() < eps && self.velocity.abs() < eps * 4.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target() {
        let mut s = Spring::apple_open(120.0);
        s.set_target(420.0);
        for _ in 0..240 {
            s.step(1.0 / 60.0);
        }
        assert!((s.value - 420.0).abs() < 0.5);
        assert!(s.is_settled(0.5));
    }
}
