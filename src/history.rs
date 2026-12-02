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
        while self.buf.len() >= self.cap {
            self.buf.pop_front();
        }
        self.buf.push_back(value);
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator<Item = &T> + '_ {
        self.buf.iter()
    }
}

impl<T: Copy> RingBuf<T> {
    pub fn to_vec(&self) -> Vec<T> {
        self.buf.iter().copied().collect()
    }
}

