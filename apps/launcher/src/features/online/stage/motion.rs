//! How the picture moves from what it shows to what it should show, and the thread that draws it.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use gpui_kit::RenderImage;
use swofty_preview::car::{CarScene, CarStage};

/// Without work for this long the graphics device is given back.
const IDLE: Duration = Duration::from_secs(20);
const REVEAL_S: f32 = 1.3;
const PACE: f32 = 6.5;

pub(super) struct Job {
    pub scene: CarScene,
    pub size: (u32, u32),
}

pub(super) struct Worker {
    pub jobs: Sender<Job>,
    pub done: Receiver<Result<Arc<RenderImage>, String>>,
}

impl Worker {
    pub(super) fn start() -> Self {
        let (jobs, job_rx) = channel();
        let (done_tx, done) = channel();
        std::thread::Builder::new()
            .name("setup-car".into())
            .spawn(move || draw(job_rx, done_tx))
            .ok();
        Self { jobs, done }
    }
}

fn draw(jobs: Receiver<Job>, done: Sender<Result<Arc<RenderImage>, String>>) {
    let mut stage: Option<CarStage> = None;
    while let Ok(job) = jobs.recv_timeout(IDLE) {
        let picture = match &mut stage {
            Some(s) => Ok(s),
            None => CarStage::new().map(|s| stage.insert(s)),
        }
        .and_then(|s| s.render(&job.scene, job.size.0, job.size.1))
        .and_then(|f| {
            crate::ui::memory_image::rgba(f.width, f.height, &f.rgba, false)
                .ok_or_else(|| "an empty picture".to_owned())
        });
        let failed = picture.is_err();
        if done.send(picture).is_err() || failed {
            return;
        }
    }
}

fn values(s: &mut CarScene) -> Vec<&mut f32> {
    let (v, p) = (&mut s.view, &mut s.pose);
    let mut out = vec![
        &mut v.yaw,
        &mut v.pitch,
        &mut v.distance,
        &mut p.front_wing,
        &mut p.rear_wing,
        &mut p.front_camber,
        &mut p.rear_camber,
        &mut p.front_toe,
        &mut p.rear_toe,
        &mut p.front_ride_height,
        &mut p.rear_ride_height,
        &mut s.focus,
    ];
    out.extend(v.target.iter_mut());
    out.extend(s.paint.iter_mut());
    out.extend(s.tyre.iter_mut());
    out.extend(s.glow.iter_mut());
    out
}

/// Moves `now` towards `goal` for `dt` seconds. False once it is there.
pub(super) fn advance(now: &mut CarScene, goal: &CarScene, dt: f32) -> bool {
    let mut goal = goal.clone();
    let k = 1. - (-dt * PACE).exp();
    let mut moving = false;
    for (a, b) in values(now).into_iter().zip(values(&mut goal)) {
        let left = *b - *a;
        if left.abs() < 0.001 + b.abs() * 1e-5 {
            *a = *b;
        } else {
            *a += left * k;
            moving = true;
        }
    }
    if now.reveal < goal.reveal {
        now.reveal = (now.reveal + dt / REVEAL_S).min(goal.reveal);
        moving = true;
    }
    moving
}

/// The same direction as `yaw`, by the shorter way from `from`.
pub(super) fn nearest(yaw: f32, from: f32) -> f32 {
    yaw + ((from - yaw) / 360.).round() * 360.
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_preview::car::{PARTS, Pose, View};

    fn scene(yaw: f32) -> CarScene {
        CarScene {
            view: View {
                yaw,
                pitch: 10.,
                distance: 7.,
                target: [0.; 3],
            },
            pose: Pose::default(),
            paint: [0.; 3],
            accent: [0.; 3],
            tyre: [0.; 4],
            reveal: 1.,
            focus: 0.,
            glow: [0.; PARTS],
        }
    }

    #[test]
    fn the_picture_arrives_and_then_rests() {
        let (mut now, goal) = (scene(-38.), scene(90.));
        now.reveal = 0.;
        let steps = (0..1000).take_while(|_| advance(&mut now, &goal, 0.016)).count();
        assert!(steps < 200, "{steps}");
        assert_eq!(now, goal);
        assert!(!advance(&mut now, &goal, 0.016));
    }

    #[test]
    fn the_camera_takes_the_shorter_way_round() {
        assert_eq!(nearest(-180., 170.), 180.);
        assert_eq!(nearest(-38., -38. + 720.), -38. + 720.);
    }
}
