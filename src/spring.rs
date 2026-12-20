//! A damped spring, parameterised the way SwiftUI does it: a response time and
//! a damping fraction. Below 1.0 the spring overshoots, which gives the island
//! its bounce.

use std::f64::consts::TAU;

/// Largest integration step. Smaller steps keep stiff springs stable when a
/// frame takes long.
const MAX_STEP: f64 = 1.0 / 240.0;

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f64,
    pub target: f64,
    velocity: f64,
    stiffness: f64,
    damping: f64,
    /// Distance from the target below which the spring counts as settled.
    epsilon: f64,
}

impl Spring {
    pub fn new(value: f64, response: f64, damping_fraction: f64, epsilon: f64) -> Self {
        let omega = TAU / response;
        Self {
            value,
            target: value,
            velocity: 0.0,
            stiffness: omega * omega,
            damping: 2.0 * damping_fraction * omega,
            epsilon,
        }
    }

    pub fn set_target(&mut self, target: f64) {
        self.target = target;
    }

    /// Jumps straight to `value` with no motion.
    pub fn snap(&mut self, value: f64) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn step(&mut self, dt: f64) {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return;
        }
        let mut remaining = dt;
        while remaining > 0.0 {
            let h = remaining.min(MAX_STEP);
            let accel = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            // Semi-implicit Euler: update velocity first, then position.
            self.velocity += accel * h;
            self.value += self.velocity * h;
            remaining -= h;
        }
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < self.epsilon && self.velocity.abs() < self.epsilon * 10.0
    }
}

#[cfg(test)]
mod tests {
    use super::Spring;

    #[test]
    fn converges_to_target() {
        let mut s = Spring::new(0.0, 0.4, 0.7, 0.01);
        s.set_target(100.0);
        for _ in 0..600 {
            s.step(1.0 / 60.0);
        }
        assert!(s.is_settled(), "spring should settle within 10 s");
        assert!(
            (s.value - 100.0).abs() < 0.01,
            "spring should end on target"
        );
    }

    #[test]
    fn underdamped_overshoots() {
        let mut s = Spring::new(0.0, 0.4, 0.6, 0.01);
        s.set_target(100.0);
        let mut peak: f64 = 0.0;
        for _ in 0..120 {
            s.step(1.0 / 60.0);
            peak = peak.max(s.value);
        }
        assert!(peak > 100.0, "damping below 1 should overshoot");
    }

    #[test]
    fn large_step_stays_stable() {
        let mut s = Spring::new(0.0, 0.2, 0.5, 0.01);
        s.set_target(1.0);
        s.step(5.0);
        assert!(s.value.is_finite(), "a long frame must not blow up");
        assert!((s.value - 1.0).abs() < 0.01, "a long frame should settle");
    }

    #[test]
    fn snap_settles_immediately() {
        let mut s = Spring::new(0.0, 0.4, 0.7, 0.01);
        s.snap(5.0);
        assert!(s.is_settled(), "snap should settle");
        assert!((s.value - 5.0).abs() < f64::EPSILON, "snap sets the value");
    }
}
