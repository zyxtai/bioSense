use glam::{Vec2, Vec3};

const LANDMARKS: usize = 21;
const STRIDE: usize = LANDMARKS * 3;
const PINCH_ENTER: f32 = 0.29;
const PINCH_EXIT: f32 = 0.44;
const REST: f32 = 0.00035;

#[cfg(target_arch = "wasm32")]
pub const BONES: [(usize, usize); 21] = [
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 4),
    (0, 5),
    (5, 6),
    (6, 7),
    (7, 8),
    (5, 9),
    (9, 10),
    (10, 11),
    (11, 12),
    (9, 13),
    (13, 14),
    (14, 15),
    (15, 16),
    (13, 17),
    (17, 0),
    (17, 18),
    (18, 19),
    (19, 20),
];

#[derive(Default)]
pub struct HandControl {
    wrist: Option<Vec2>,
    tip: Vec2,
    anchor: Vec2,
    center: Vec2,
    delta: Vec2,
    pinched: bool,
    time: Option<f64>,
    span: Option<f32>,
}

pub struct HandFrame {
    #[cfg_attr(test, allow(dead_code))]
    pub landmarks: [Vec2; LANDMARKS],
    #[cfg_attr(test, allow(dead_code))]
    pub tip: Vec2,
    pub orbit: Vec2,
    pub zoom: f32,
    pub pinched: bool,
}

impl HandControl {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn frame(&mut self, packet: &[f32], timestamp: f64, aspect: f32) -> Option<HandFrame> {
        if !timestamp.is_finite()
            || self
                .time
                .is_some_and(|last| timestamp < last || timestamp - last > 240.0)
        {
            self.reset();
        }
        let mut hands = packet
            .as_chunks::<STRIDE>()
            .0
            .iter()
            .filter_map(|coordinates| {
                let coordinates = coordinates.as_chunks::<3>().0;
                let points = std::array::from_fn(|index| Vec3::from_array(coordinates[index]));
                let wrist = points[0].truncate();
                points
                    .iter()
                    .all(|point| point.is_finite())
                    .then_some((wrist, points))
            })
            .take(2)
            .collect::<Vec<_>>();
        if hands.is_empty() {
            self.reset();
            return None;
        }
        if let Some(wrist) = self.wrist {
            hands.sort_by(|a, b| {
                a.0.distance_squared(wrist)
                    .total_cmp(&b.0.distance_squared(wrist))
            });
        }
        let (wrist, points) = hands[0];
        let tip = points[8].truncate();
        let center = (points[4] + points[8]).truncate() * 0.5;
        let scale = Vec3::new(1.0, aspect.clamp(0.35, 2.5), 0.55);
        let size =
            |points: &[Vec3; LANDMARKS]| ((points[9] - points[0]) * scale).length().max(0.035);
        let pinch_ratio =
            |points: &[Vec3; LANDMARKS]| ((points[4] - points[8]) * scale).length() / size(points);
        let pinched = pinch_ratio(&points)
            <= if self.pinched {
                PINCH_EXIT
            } else {
                PINCH_ENTER
            };
        let dt = self
            .time
            .map_or(16.7, |last| (timestamp - last).clamp(1.0, 67.0)) as f32;
        let adjust = 1.0 - (-dt / 44.0).exp();
        let new_hand = self
            .wrist
            .is_none_or(|previous| previous.distance(wrist) > 0.3);
        self.tip = if new_hand {
            tip
        } else {
            self.tip.lerp(tip, adjust)
        };

        let mut orbit = Vec2::ZERO;
        let mut zoom = 1.0;
        let span = hands
            .get(1)
            .filter(|(_, other)| pinched && pinch_ratio(other) < PINCH_EXIT)
            .map(|(_, other)| {
                (center - (other[4] + other[8]).truncate() * 0.5)
                    .length()
                    .max(0.035)
            });
        if new_hand || (pinched && !self.pinched) || span.is_some() != self.span.is_some() {
            self.center = center;
            self.anchor = center;
            self.delta = Vec2::ZERO;
        } else if let Some((span, last)) = span.zip(self.span) {
            zoom = (last / span).powf(adjust * 1.8).clamp(0.94, 1.06);
            self.delta = Vec2::ZERO;
        } else if pinched {
            self.center = self.center.lerp(center, adjust);
            orbit = (self.center - self.anchor).clamp(Vec2::splat(-0.10), Vec2::splat(0.10));
            self.anchor = self.center;
            self.delta = orbit;
        } else {
            self.delta *= (-dt / 34.0).exp();
            if self.delta.length() > REST {
                orbit = self.delta * 0.44;
            } else {
                self.delta = Vec2::ZERO;
            }
        }

        self.span = span;
        self.wrist = Some(wrist);
        self.pinched = pinched;
        self.time = Some(timestamp);
        Some(HandFrame {
            landmarks: points.map(Vec3::truncate),
            tip: self.tip,
            orbit,
            zoom,
            pinched,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f32, gap: f32) -> Vec<f32> {
        let mut points = [0.0; STRIDE];
        for point in points.chunks_exact_mut(3) {
            point.copy_from_slice(&[x, 0.7, 0.0]);
        }
        points[9 * 3 + 1] = 0.5;
        points[8 * 3 + 1] = 0.3;
        points[4 * 3] += gap;
        points[4 * 3 + 1] = 0.3;
        points.to_vec()
    }

    #[test]
    fn pinch_requires_contact_and_keeps_grab_until_release() {
        let mut hand = HandControl::default();
        let mut frame = |x, gap, timestamp| hand.frame(&pose(x, gap), timestamp, 1.0).unwrap();
        assert_eq!(frame(0.4, 0.12, 0.0).orbit, Vec2::ZERO);
        assert!(!frame(0.42, 0.07, 16.0).pinched);
        assert!(frame(0.42, 0.04, 32.0).pinched);
        let moved = frame(0.49, 0.07, 48.0);
        assert!(moved.pinched && moved.orbit.x > 0.0);
        let released = frame(0.65, 0.1, 64.0);
        assert!(!released.pinched && released.orbit.x < moved.orbit.x);
        for i in 5..13 {
            frame(0.66, 0.12, 16.0 * f64::from(i));
        }
        assert_eq!(frame(0.66, 0.12, 210.0).orbit, Vec2::ZERO);
        assert!(hand.frame(&[], 225.0, 1.0).is_none());
        assert_eq!(
            hand.frame(&pose(0.1, 0.01), 250.0, 1.0).unwrap().orbit,
            Vec2::ZERO
        );
    }

    #[test]
    fn two_pinches_zoom_without_orbiting() {
        let mut control = HandControl::default();
        let both = [pose(0.4, 0.02), pose(0.6, 0.02)].concat();
        assert_eq!(control.frame(&both, 0.0, 1.0).unwrap().zoom, 1.0);
        let spread = [pose(0.35, 0.02), pose(0.65, 0.02)].concat();
        let frame = control.frame(&spread, 25.0, 1.0).unwrap();
        assert!(frame.zoom < 1.0);
        assert_eq!(frame.orbit, Vec2::ZERO);
    }
}
