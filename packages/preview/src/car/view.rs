//! Where the setup car is looked at from, how its setup stands on the model, and the matrices of both.

pub type Vec3 = [f32; 3];
/// Column major, as the shader reads it.
pub type Mat4 = [[f32; 4]; 4];

const FOV: f32 = std::f32::consts::FRAC_PI_6;
const NEAR: f32 = 0.1;
const FAR: f32 = 60.;
const IDENTITY: Mat4 = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];

/// The car's nose points along -y, its left is +x and z is up. Lengths are metres, angles degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
}

/// The setup values that move something on the car. The angles are drawn larger than they are, to be seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub front_wing: f32,
    pub rear_wing: f32,
    pub front_camber: f32,
    pub rear_camber: f32,
    pub front_toe: f32,
    pub rear_toe: f32,
    pub front_ride_height: f32,
    pub rear_ride_height: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            front_wing: 25.,
            rear_wing: 25.,
            front_camber: -3.,
            rear_camber: -1.5,
            front_toe: 0.05,
            rear_toe: 0.2,
            front_ride_height: 30.,
            rear_ride_height: 50.,
        }
    }
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt().max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|c| std::array::from_fn(|r| (0..4).map(|k| a[k][r] * b[c][k]).sum()))
}

/// A turn of `angle` radians around the x (0), y (1) or z (2) axis through `at`.
fn turn(axis: usize, angle: f32, at: Vec3) -> Mat4 {
    let (s, c) = angle.sin_cos();
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut m = IDENTITY;
    m[u][u] = c;
    m[u][v] = s;
    m[v][u] = -s;
    m[v][v] = c;
    m[3][u] = at[u] - c * at[u] + s * at[v];
    m[3][v] = at[v] - s * at[u] - c * at[v];
    m
}

impl View {
    pub fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        let t = self.target;
        [
            t[0] - self.distance * cp * sy,
            t[1] - self.distance * cp * cy,
            t[2] + self.distance * sp,
        ]
    }

    pub(super) fn matrix(&self, aspect: f32) -> Mat4 {
        let eye = self.eye();
        let forward = unit(sub(self.target, eye));
        let side = unit(cross(forward, [0., 0., 1.]));
        let up = cross(side, forward);
        let column = |k: usize| [side[k], up[k], -forward[k], 0.];
        let place = [-dot(side, eye), -dot(up, eye), dot(forward, eye), 1.];
        let look = [column(0), column(1), column(2), place];
        let t = 1. / (FOV / 2.).tan();
        let mut lens = [[0.; 4]; 4];
        lens[0][0] = t / aspect.max(0.01);
        lens[1][1] = t;
        lens[2][2] = FAR / (NEAR - FAR);
        lens[2][3] = -1.;
        lens[3][2] = NEAR * FAR / (NEAR - FAR);
        mul(&lens, &look)
    }

    /// Where a point of the car is in the picture: 0,0 is its top left and 1,1 its bottom right.
    pub fn project(&self, aspect: f32, at: Vec3) -> Option<[f32; 2]> {
        let m = self.matrix(aspect);
        let p: [f32; 4] =
            std::array::from_fn(|r| m[0][r] * at[0] + m[1][r] * at[1] + m[2][r] * at[2] + m[3][r]);
        (p[3] > NEAR).then(|| [0.5 + p[0] / p[3] / 2., 0.5 - p[1] / p[3] / 2.])
    }
}

/// One matrix for each part of the model, in its order.
pub(super) fn parts(pose: &Pose, wheels: &[Vec3; 4]) -> [Mat4; super::PARTS] {
    let near = |v: f32, lo: f32, hi: f32| {
        if v.is_finite() {
            v.clamp(lo, hi)
        } else {
            (lo + hi) / 2.
        }
    };
    let front = (near(pose.front_ride_height, 10., 60.) - 30.) / 20. * 0.035;
    let rear = (near(pose.rear_ride_height, 25., 110.) - 50.) / 20. * 0.03;
    let (y0, y1) = (wheels[0][1], wheels[2][1]);
    let mut body = turn(0, ((rear - front) / (y1 - y0)).atan(), [0., y0, 0.3]);
    body[3][2] += front;
    let mut out = [body; super::PARTS];
    let flap = |v: f32, most: f32| ((near(v, 0., 50.) - 25.) / 25. * most).to_radians();
    out[super::REAR_FLAP] = mul(&body, &turn(0, flap(pose.rear_wing, 16.), [0., 1.5, 0.88]));
    out[super::FRONT_FLAP] = mul(&body, &turn(0, flap(pose.front_wing, 13.), [0., -2.62, 0.2]));
    for (i, w) in wheels.iter().enumerate() {
        let side = if w[0] > 0. { 1. } else { -1. };
        let ground = [w[0], w[1], 0.];
        let (camber, toe) = if i < 2 {
            (pose.front_camber, near(pose.front_toe, -1., 1.))
        } else {
            (pose.rear_camber, -near(pose.rear_toe, -1., 1.))
        };
        let lean = turn(1, (near(camber, -6., 2.) * 2.4 * side).to_radians(), ground);
        out[super::FIRST_WHEEL + i] = mul(&lean, &turn(2, (toe * 14. * side).to_radians(), ground));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHEELS: [Vec3; 4] = [
        [0.7, -2., 0.33],
        [-0.7, -2., 0.33],
        [0.7, 1.3, 0.3],
        [-0.7, 1.3, 0.3],
    ];

    fn at(m: &Mat4, p: Vec3) -> Vec3 {
        std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
    }

    #[test]
    fn the_view_looks_at_its_target_and_the_nose_is_on_the_right_side() {
        let v = View {
            yaw: -90.,
            pitch: 10.,
            distance: 8.,
            target: [0., 0., 0.4],
        };
        let c = v.project(2., [0., 0., 0.4]).unwrap();
        assert!((c[0] - 0.5).abs() < 1e-4 && (c[1] - 0.5).abs() < 1e-4);
        let nose = v.project(2., [0., -3., 0.4]).unwrap();
        let tail = v.project(2., [0., 1.8, 0.4]).unwrap();
        assert!(nose[0] < tail[0]);
        assert!(v.project(2., v.eye()).is_none());
    }

    #[test]
    fn a_turn_keeps_its_axis_and_negative_camber_leans_both_wheels_in() {
        let m = turn(0, 1., [0., 2., 3.]);
        let p = at(&m, [5., 2., 3.]);
        assert!((p[0] - 5.).abs() < 1e-5 && (p[1] - 2.).abs() < 1e-5 && (p[2] - 3.).abs() < 1e-5);
        let all = parts(
            &Pose {
                front_camber: -3.5,
                ..Pose::default()
            },
            &WHEELS,
        );
        for (i, w) in WHEELS.iter().enumerate().take(2) {
            let top = at(&all[super::super::FIRST_WHEEL + i], [w[0], w[1], 0.66]);
            assert!(top[0].abs() < w[0].abs(), "{top:?}");
        }
    }

    #[test]
    fn front_toe_points_the_wheels_out_and_rear_toe_points_them_in() {
        let all = parts(
            &Pose {
                front_camber: 0.,
                rear_camber: 0.,
                front_toe: 0.1,
                rear_toe: 0.3,
                ..Pose::default()
            },
            &WHEELS,
        );
        for (i, w) in WHEELS.iter().enumerate() {
            let ahead = at(&all[super::super::FIRST_WHEEL + i], [w[0], w[1] - 0.3, w[2]]);
            assert_eq!(ahead[0].abs() > w[0].abs(), i < 2, "{i} {ahead:?}");
        }
    }

    #[test]
    fn a_value_out_of_range_never_breaks_the_model() {
        let all = parts(
            &Pose {
                front_wing: f32::NAN,
                rear_ride_height: 1e9,
                ..Pose::default()
            },
            &WHEELS,
        );
        assert!(
            all.iter()
                .flatten()
                .flatten()
                .all(|v| v.is_finite() && v.abs() < 20.)
        );
    }
}
