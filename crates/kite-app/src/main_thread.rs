//! Run a closure on the main thread (which is also CEF's UI thread here), at
//! a point where zgx and the tab model are not borrowed.
use std::ffi::c_void;

#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}
unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

type Job = Box<dyn FnOnce() + Send>;

extern "C" fn deliver(context: *mut c_void) {
    let job = unsafe { Box::from_raw(context as *mut Job) };
    zgx::native_view::post(move || job());
}

/// From any thread. Jobs run in the order they were sent.
pub fn run(f: impl FnOnce() + Send + 'static) {
    let job: Box<Job> = Box::new(Box::new(f));
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(job) as *mut c_void, deliver) };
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
