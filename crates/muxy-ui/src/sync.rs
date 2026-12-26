use std::sync::{LockResult, Mutex, MutexGuard, PoisonError};

pub(crate) trait Unpoison<T> {
    fn unpoison(self) -> T;
}

impl<T> Unpoison<T> for LockResult<T> {
    fn unpoison(self) -> T {
        self.unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unpoison()
}
