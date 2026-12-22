use std::collections::{HashMap, VecDeque};

pub(super) const MAX_READS: usize = 32;
const MAX_WAITING: usize = 4096;

pub(super) struct AssetQueue<T> {
    reading: HashMap<u64, Option<T>>,
    waiting: VecDeque<(u64, T, String)>,
}

impl<T> Default for AssetQueue<T> {
    fn default() -> Self {
        Self {
            reading: HashMap::new(),
            waiting: VecDeque::new(),
        }
    }
}

impl<T> AssetQueue<T> {
    pub(super) fn push(&mut self, id: u64, request: T, path: String) -> Result<(), T> {
        if self.waiting.len() >= MAX_WAITING {
            return Err(request);
        }
        self.waiting.push_back((id, request, path));
        Ok(())
    }

    pub(super) fn start_next(&mut self) -> Option<(u64, String)> {
        if self.reading.len() >= MAX_READS {
            return None;
        }
        let (id, request, path) = self.waiting.pop_front()?;
        self.reading.insert(id, Some(request));
        Some((id, path))
    }

    pub(super) fn finish(&mut self, id: u64) -> Option<T> {
        self.reading.remove(&id).flatten()
    }

    #[cfg(any(target_os = "macos", test))]
    pub(super) fn cancel(&mut self, matches: impl Fn(&T) -> bool) {
        self.waiting.retain(|(_, request, _)| !matches(request));
        for request in self.reading.values_mut() {
            if request.as_ref().is_some_and(&matches) {
                *request = None;
            }
        }
    }

    pub(super) fn drain(&mut self) -> Vec<T> {
        let waiting = self.waiting.drain(..).map(|(_, request, _)| request);
        self.reading
            .drain()
            .filter_map(|(_, request)| request)
            .chain(waiting)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(queue: &mut AssetQueue<u64>, ids: std::ops::Range<u64>) {
        for id in ids {
            assert_eq!(queue.push(id, id, id.to_string()), Ok(()));
        }
    }

    #[test]
    fn a_burst_over_the_limit_is_read_in_order_and_never_all_at_once() {
        let mut queue = AssetQueue::default();
        push(&mut queue, 0..200);
        let mut reading = VecDeque::new();
        let mut served = Vec::new();
        loop {
            while let Some((id, path)) = queue.start_next() {
                assert_eq!(path, id.to_string());
                reading.push_back(id);
            }
            assert!(reading.len() <= MAX_READS);
            let Some(id) = reading.pop_front() else {
                break;
            };
            served.push(queue.finish(id).expect("a request to answer"));
        }
        assert_eq!(served, (0..200).collect::<Vec<_>>());
    }

    #[test]
    fn a_cancelled_request_is_never_answered_and_its_read_keeps_its_place() {
        let mut queue = AssetQueue::default();
        let reads = MAX_READS as u64;
        push(&mut queue, 0..reads + 2);
        while queue.start_next().is_some() {}
        queue.cancel(|request| *request == 0 || *request == reads);
        assert_eq!(queue.start_next(), None, "the cancelled read still runs");
        assert_eq!(queue.finish(0), None);
        assert_eq!(
            queue.start_next(),
            Some((reads + 1, (reads + 1).to_string()))
        );
        assert_eq!(queue.drain().len(), MAX_READS);
    }

    #[test]
    fn waiting_requests_are_bounded() {
        let mut queue = AssetQueue::default();
        push(&mut queue, 0..MAX_WAITING as u64);
        assert_eq!(queue.push(9999, 9999, String::new()), Err(9999));
    }
}
