use std::{panic, process};

use libc::{c_int, c_void};

use crate::ffi::*;

pub struct Interrupt {
	pub interrupt: AVIOInterruptCB,
}

extern "C" fn callback(opaque: *mut c_void) -> c_int {
	let result = panic::catch_unwind(|| unsafe {
		let closure = &mut *(opaque as *mut Box<dyn FnMut() -> bool>);
		closure()
	});
	match result {
		Ok(ret) => ret as c_int,
		Err(_) => process::abort(),
	}
}

pub fn new<F>(opaque: Box<F>) -> Interrupt
where
	F: FnMut() -> bool,
{
	let opaque: Box<Box<dyn FnMut() -> bool>> = Box::new(opaque);
	let interrupt_cb = AVIOInterruptCB {
		callback: Some(callback),
		opaque: Box::into_raw(opaque) as *mut c_void,
	};
	Interrupt {
		interrupt: interrupt_cb,
	}
}

/// Frees the closure behind the `opaque` of a callback made by [`new`], if
/// there is one. Nothing may call the callback any more.
pub(crate) unsafe fn free(opaque: *mut c_void) {
	if !opaque.is_null() {
		drop(Box::from_raw(opaque as *mut Box<dyn FnMut() -> bool>));
	}
}
