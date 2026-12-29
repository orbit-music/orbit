//! How the verses move: each hangs on its own spring, and the ones further on follow a little
//! later, so a new line pulls the rest along like a chain.

/// How hard the springs pull, and how much they are slowed down. Barely any overshoot.
const PULL: f32 = 95.;
const DRAG: f32 = 17.;
/// How much later each verse follows than the one before, and how many keep adding to that.
const DELAY: f32 = 0.045;
const MOST_DELAYED: usize = 9;
/// How fast verses light up and dim, and breaks open and close.
const LIGHT: f32 = 7.;
const OPEN: f32 = 8.;
/// Longer steps would make the springs jump.
const STEP: f32 = 1. / 120.;
/// How far below its place a verse starts out when the lyrics appear.
const RISE: f32 = 90.;

/// Close enough to its goal to be there.
const NEAR: f32 = 0.1;

#[derive(Clone, Copy, Debug)]
pub struct Moving {
    /// Where its top is, from the top of the view.
    pub top: f32,
    speed: f32,
    /// How lit it is, from 0 to 1.
    pub light: f32,
    /// How much of its height it takes, from 0 to 1.
    pub open: f32,
}

/// Where a verse is supposed to be.
#[derive(Clone, Copy, Debug)]
pub struct Goal {
    pub height: f32,
    pub lit: bool,
    pub open: bool,
}

pub struct Motion {
    verses: Vec<Moving>,
    /// How far all of it is scrolled, and how far it was before that.
    scroll: f32,
    before: f32,
    since_change: f32,
    /// Which verses follow late: those after the current one when moving on, or those before it
    /// when moving back.
    current: usize,
    /// Follows the hand instead of the music.
    held: bool,
    placed: bool,
}

impl Motion {
    pub fn new(count: usize) -> Self {
        let hidden = Moving {
            top: 0.,
            speed: 0.,
            light: 0.,
            open: 1.,
        };
        Self {
            verses: vec![hidden; count],
            scroll: 0.,
            before: 0.,
            since_change: 0.,
            current: 0,
            held: false,
            placed: false,
        }
    }

    pub fn verses(&self) -> &[Moving] {
        &self.verses
    }

    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Scrolls to where the music is, one verse after the other.
    pub fn follow(&mut self, scroll: f32, current: usize) {
        self.held = false;
        if self.current != current || (scroll - self.scroll).abs() > 1. {
            // Whoever is still waiting for the last change goes on from there.
            self.before = self.scroll;
            self.since_change = 0.;
        }
        self.scroll = scroll;
        self.current = current;
    }

    /// Scrolls all verses at once, by hand.
    pub fn hold(&mut self, scroll: f32) {
        let moved = scroll - self.scroll;
        for verse in &mut self.verses {
            verse.top -= moved;
        }
        self.scroll = scroll;
        self.before = scroll;
        self.held = true;
    }

    /// Moves everything on by `elapsed` seconds. Returns whether anything still moves.
    pub fn advance(&mut self, goals: &[Goal], elapsed: f32) -> bool {
        self.since_change += elapsed;
        let mut moving = !self.placed;
        for (verse, goal) in self.verses.iter_mut().zip(goals) {
            moving |= approach(&mut verse.light, goal.lit, LIGHT * elapsed);
            if self.placed {
                moving |= approach(&mut verse.open, goal.open, OPEN * elapsed);
            } else {
                verse.open = if goal.open { 1. } else { 0. };
            }
        }
        let forward = self.scroll >= self.before;
        let mut top = 0.;
        for (ix, (verse, goal)) in self.verses.iter_mut().zip(goals).enumerate() {
            let behind = if forward {
                ix.saturating_sub(self.current)
            } else {
                self.current.saturating_sub(ix)
            };
            let delay = DELAY * behind.min(MOST_DELAYED) as f32;
            let waits = !self.held && self.since_change < delay;
            let goal_top = top - if waits { self.before } else { self.scroll };
            top += goal.height * verse.open;
            if !self.placed {
                verse.top = goal_top + RISE + 14. * behind.min(MOST_DELAYED) as f32;
            }
            let springs = verse.spring_to(goal_top, elapsed);
            moving |= waits || springs;
        }
        self.placed = true;
        moving
    }

    /// Puts everything where it belongs at once.
    pub fn settle(&mut self, goals: &[Goal]) {
        self.before = self.scroll;
        self.placed = true;
        let mut top = 0.;
        for (verse, goal) in self.verses.iter_mut().zip(goals) {
            verse.light = if goal.lit { 1. } else { 0. };
            verse.open = if goal.open { 1. } else { 0. };
            (verse.top, verse.speed) = (top - self.scroll, 0.);
            top += goal.height * verse.open;
        }
    }
}

impl Moving {
    fn spring_to(&mut self, goal: f32, elapsed: f32) -> bool {
        let mut left = elapsed;
        while left > 0. {
            let step = left.min(STEP);
            self.speed += (PULL * (goal - self.top) - DRAG * self.speed) * step;
            self.top += self.speed * step;
            left -= step;
        }
        let there = (goal - self.top).abs() < NEAR && self.speed.abs() < 1.;
        if there {
            (self.top, self.speed) = (goal, 0.);
        }
        !there
    }
}

/// Returns whether it is still on its way.
fn approach(value: &mut f32, on: bool, amount: f32) -> bool {
    let goal = if on { 1. } else { 0. };
    *value += (goal - *value) * amount.min(1.);
    let there = (goal - *value).abs() < 0.004;
    if there {
        *value = goal;
    }
    !there
}

/// From 0 to 1 without corners.
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOAL: Goal = Goal {
        height: 50.,
        lit: false,
        open: true,
    };

    fn settled(count: usize) -> (Motion, Vec<Goal>) {
        let (mut motion, goals) = (Motion::new(count), vec![GOAL; count]);
        motion.settle(&goals);
        (motion, goals)
    }

    #[test]
    fn verses_follow_one_after_the_other_and_never_collide() {
        let (mut motion, goals) = settled(8);
        motion.follow(100., 2);
        let mut frames = 0;
        while motion.advance(&goals, 1. / 60.) {
            for pair in motion.verses().windows(2) {
                assert!(pair[1].top - pair[0].top > 49., "at frame {frames}");
            }
            frames += 1;
            assert!(frames < 180, "it comes to rest");
        }
        let tops: Vec<_> = motion.verses().iter().map(|verse| verse.top).collect();
        assert_eq!(tops, [-100., -50., 0., 50., 100., 150., 200., 250.]);
    }

    #[test]
    fn going_back_does_not_make_verses_collide_either() {
        let (mut motion, goals) = settled(8);
        motion.follow(250., 5);
        while motion.advance(&goals, 1. / 60.) {}
        motion.follow(50., 1);
        while motion.advance(&goals, 1. / 60.) {
            let tops = motion.verses().windows(2);
            assert!(tops.into_iter().all(|pair| pair[1].top - pair[0].top > 49.));
        }
    }

    #[test]
    fn scrolling_by_hand_moves_everything_at_once() {
        let (mut motion, goals) = settled(3);
        motion.hold(30.);
        motion.advance(&goals, 1. / 60.);
        let tops: Vec<_> = motion.verses().iter().map(|verse| verse.top).collect();
        assert_eq!(tops, [-30., 20., 70.]);
    }

    #[test]
    fn closed_breaks_take_no_room() {
        let (mut motion, mut goals) = settled(3);
        goals[1].open = false;
        while motion.advance(&goals, 1. / 60.) {}
        assert_eq!(motion.verses()[2].top, 50.);
    }
}
