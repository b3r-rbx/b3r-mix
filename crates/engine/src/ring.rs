//! A bounded queue of stereo frames between two audio threads.

use crate::Frame;
use std::collections::VecDeque;
use std::sync::Mutex;

/// Holds one second, far more than is ever needed in normal running.
const CAPACITY: usize = crate::SAMPLE_RATE as usize;

pub struct Ring {
    frames: Mutex<VecDeque<Frame>>,
}

impl Default for Ring {
    fn default() -> Self {
        Self {
            frames: Mutex::new(VecDeque::with_capacity(CAPACITY)),
        }
    }
}

impl Ring {
    /// Adds frames, dropping the oldest ones if nobody has been reading.
    pub fn push(&self, frames: &[Frame]) {
        let mut queue = self.lock();
        let frames = &frames[frames.len().saturating_sub(CAPACITY)..];
        let excess = (queue.len() + frames.len()).saturating_sub(CAPACITY);
        queue.drain(..excess);
        queue.extend(frames);
    }

    /// Moves up to `count` frames onto the end of `out`.
    pub fn pop_into(&self, out: &mut Vec<Frame>, count: usize) {
        let mut queue = self.lock();
        let count = count.min(queue.len());
        out.extend(queue.drain(..count));
    }

    pub fn discard(&self, count: usize) {
        let mut queue = self.lock();
        let count = count.min(queue.len());
        queue.drain(..count);
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<Frame>> {
        // A panic elsewhere can't leave the queue in a bad state, so keep going.
        self.frames.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_frames_when_full() {
        let ring = Ring::default();
        for i in 0..CAPACITY + 10 {
            ring.push(&[[i as f32, 0.0]]);
        }
        let mut out = Vec::new();
        ring.pop_into(&mut out, 1);
        assert_eq!(ring.len(), CAPACITY - 1);
        assert_eq!(out[0][0], 10.0);
    }
}
