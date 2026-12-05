//! Run a closure on the main thread (which is also CEF's UI thread here), at
//! a point where zgx and the tab model are not borrowed. Jobs go through the
//! main dispatch queue, which runs from the run loop with the display asleep
//! too (not `zgx::native_view::post`: zgx runs those with its frames).
use std::{collections::VecDeque, ffi::c_void, sync::Mutex, time::Duration};

#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}
unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

type Job = Box<dyn FnOnce() + Send>;

static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());

/// From any thread. Jobs run in the order they were sent.
pub fn run(f: impl FnOnce() + Send + 'static) {
    JOBS.lock().unwrap().push_back(Box::new(f));
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), deliver) };
}

extern "C" fn deliver(_: *mut c_void) {
    drain();
}

fn drain() {
    // Inside a nested run loop under a tab call: try again later, in order.
    if crate::tabs::busy() {
        crate::engine::run_after(Duration::from_millis(1), drain);
        return;
    }
    loop {
        let Some(job) = JOBS.lock().unwrap().pop_front() else { return };
        job();
    }
}

extern "C" fn deliver_now(context: *mut c_void) {
    let job = unsafe { Box::from_raw(context as *mut Job) };
    job();
}

/// Straight from the main dispatch queue, which also runs while a modal panel
/// is up (zgx's loop doesn't). Only for code that doesn't touch zgx.
pub fn run_in_modal(f: impl FnOnce() + Send + 'static) {
    let job: Box<Job> = Box::new(Box::new(f));
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(job) as *mut c_void, deliver_now) };
}
