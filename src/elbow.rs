//! Where people have their elbow when the hand is somewhere: a small net of 3108 numbers that has seen recorded people carry, lift,
//! push and hold things. It learned from RoboMoCap (Deshmukh et al. 2026, CC BY 4.0) and knows angles only, no person of it.
use glam::Vec3;

/// The ranges it has seen, then the weights: 13 - 64 - 32 - 4.
static NUMBERS: &[u8] = include_bytes!("elbow.bin");
const IN: usize = 13;

/// An arm as the chest sees it: every direction is told as (forward, outwards, up). `wrist` is counted from the shoulder in lengths
/// of the arm, `upper` is the share of the upper arm in it.
pub struct Arm {
    pub wrist: Vec3,
    pub palm: Vec3,
    pub fingers: Vec3,
    pub upper: f32,
    pub down: Vec3,
}

/// `turn` is the angle of the elbow around the line from the shoulder to the wrist, in degrees: zero is up, ninety outwards, a
/// hundred and eighty down. `sure` goes from nought to one: there are places where people do as they please.
#[derive(Clone, Copy, Debug)]
pub struct Guess {
    pub turn: f32,
    pub sure: f32,
}

pub fn guess(a: &Arm) -> Guess {
    let n = |i: usize| f32::from_le_bytes(NUMBERS[i * 4..i * 4 + 4].try_into().unwrap_or_default());
    let mut x = vec![0.0f32; IN];
    for (i, v) in [a.wrist, a.palm, a.fingers].iter().enumerate() {
        x[i * 3..i * 3 + 3].copy_from_slice(&v.to_array());
    }
    x[9] = a.upper;
    x[10..13].copy_from_slice(&a.down.to_array());
    // Beyond what it has seen it answers for the nearest thing it has.
    let mut far = 0.0f32;
    for (i, v) in x.iter_mut().enumerate() {
        let c = v.clamp(n(i), n(IN + i));
        if i < 3 {
            far = far.max((*v - c).abs());
        }
        *v = c;
    }
    let mut at = IN * 2;
    let sizes = [IN, 64, 32, 4];
    for (k, s) in sizes.windows(2).enumerate() {
        let (from, to) = (s[0], s[1]);
        let y: Vec<f32> = (0..to)
            .map(|j| {
                let v = (0..from).map(|i| n(at + j * from + i) * x[i]).sum::<f32>() + n(at + from * to + j);
                if k + 2 < sizes.len() { v / (1.0 + (-v).exp()) } else { v }
            })
            .collect();
        at += from * to + to;
        x = y;
    }
    Guess { turn: x[1].atan2(x[0]).to_degrees(), sure: (x[0].hypot(x[1]) * (1.0 - far * 2.0)).clamp(0.0, 1.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(wrist: [f32; 3], palm: [f32; 3], fingers: [f32; 3]) -> Guess {
        guess(&Arm {
            wrist: wrist.into(),
            palm: Vec3::from(palm).normalize(),
            fingers: Vec3::from(fingers).normalize(),
            upper: 0.55,
            down: Vec3::new(0.0, 0.0, -1.0),
        })
    }

    #[test]
    fn it_answers_as_it_did_where_it_learned() {
        let g = guess(&Arm {
            wrist: Vec3::new(0.09453, 0.29745, -0.93606),
            palm: Vec3::new(-0.64041, -0.75907, -0.11700),
            fingers: Vec3::new(0.10459, 0.06473, -0.99241),
            upper: 0.59399,
            down: Vec3::new(0.12943, 0.06563, -0.98941),
        });
        assert!((g.turn - 56.73).abs() < 0.1 && (g.sure - 1.0).abs() < 0.002, "{g:?}");
    }

    #[test]
    fn elbows_are_where_people_have_them() {
        // A hand in front of the belly, palm to the body: the elbow is out and down, neither straight down nor as high as the shoulder.
        let g = told([0.45, -0.15, -0.45], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
        assert!((95.0..175.0).contains(&g.turn), "belly {g:?}");
        // A hand held out to be shaken: the elbow is under it, a little outside.
        let g = told([0.6, 0.0, -0.4], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        assert!((115.0..180.0).contains(&g.turn), "handshake {g:?}");
        // Far beyond any arm it says that it does not know.
        assert!(told([3.0, 0.0, 0.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]).sure < 0.05);
    }
}
