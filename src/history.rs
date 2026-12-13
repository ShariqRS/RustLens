use std::collections::VecDeque;

pub const HISTORY_LEN: usize = 120;

#[derive(Debug, Clone)]
pub struct RingBuf<T> {
    buf: VecDeque<T>,
    cap: usize,
}

impl<T> RingBuf<T> {
    pub fn new(cap: usize) -> Self {
        Self {
            buf: VecDeque::with_capacity(cap),
            cap,
        }
    }

    pub fn push(&mut self, value: T) {
        if self.cap == 0 {
            return;
        }
        if self.buf.len() >= self.cap {
            self.buf.pop_front();
        }
        self.buf.push_back(value);
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> + '_ {
        self.buf.iter()
    }

    pub fn last(&self) -> Option<&T> {
        self.buf.back()
    }

    /// The newest `n` items, oldest first.
    pub fn tail(&self, n: usize) -> impl Iterator<Item = &T> + '_ {
        self.buf.iter().skip(self.buf.len().saturating_sub(n))
    }
}