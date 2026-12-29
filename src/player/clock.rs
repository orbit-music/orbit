use std::time::Instant;

/// A position in a track that moves on by itself while running.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    /// The position in seconds when it was last set.
    position: f32,
    running_since: Option<Instant>,
}

impl Clock {
    pub fn running(position: f32) -> Self {
        Self {
            position,
            running_since: Some(Instant::now()),
        }
    }

    pub fn stopped(position: f32) -> Self {
        Self {
            position,
            running_since: None,
        }
    }

    /// The same clock at another position, still running if it was.
    pub fn moved_to(self, position: f32) -> Self {
        match self.running_since {
            Some(_) => Self::running(position),
            None => Self::stopped(position),
        }
    }

    pub fn position(self) -> f32 {
        let elapsed = self
            .running_since
            .map_or(0., |since| since.elapsed().as_secs_f32());
        self.position + elapsed
    }
}

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use super::*;

    #[test]
    fn only_a_running_clock_moves_on() {
        let (running, stopped) = (Clock::running(10.), Clock::stopped(10.));
        let moved = running.moved_to(50.);
        thread::sleep(Duration::from_millis(5));
        assert!(running.position() > 10.);
        assert!(moved.position() > 50.);
        assert_eq!(stopped.position(), 10.);
        assert_eq!(stopped.moved_to(50.).position(), 50.);
    }
}
