pub use crate::util::format::{pixel, sample, Pixel, Sample};
use crate::util::interrupt;

pub mod io;
pub mod stream;
pub use self::stream::{Stream, StreamMut};

pub mod chapter;

pub mod context;
pub use self::context::Context;

pub mod format;
pub use self::format::{all, flag, input, output, Flags, Input, Output};

pub mod network;

use std::ffi::CString;
use std::{
	ffi::{CStr, OsStr},
	ptr,
	str::from_utf8_unchecked,
};

use crate::{ffi::*, util::from_os_str, Dictionary, Error, Format};

pub fn version() -> u32 {
	unsafe { avformat_version() }
}

pub fn configuration() -> &'static str {
	unsafe { from_utf8_unchecked(CStr::from_ptr(avformat_configuration()).to_bytes()) }
}

pub fn license() -> &'static str {
	unsafe { from_utf8_unchecked(CStr::from_ptr(avformat_license()).to_bytes()) }
}

pub fn open(path_or_url: impl AsRef<OsStr>, format: &Format) -> Result<Context, Error> {
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);

		match *format {
			Format::Input(ref format) => {
				match avformat_open_input(&mut ps, path.as_ptr(), format.as_ptr() as *mut _, ptr::null_mut()) {
					0 => Ok(Context::Input(context::Input::wrap(ps))),
					e => Err(Error::from(e)),
				}
			}

			Format::Output(ref format) => {
				match avformat_alloc_output_context2(&mut ps, format.as_ptr() as *mut _, ptr::null(), path.as_ptr()) {
					0 => match avio_open(&mut (*ps).pb, path.as_ptr(), AVIO_FLAG_WRITE) {
						0 => Ok(Context::Output(context::Output::wrap(ps))),
						e => Err(Error::from(e)),
					},

					e => Err(Error::from(e)),
				}
			}
		}
	}
}

pub fn open_with(path_or_url: impl AsRef<OsStr>, format: &Format, options: Dictionary) -> Result<Context, Error> {
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);
		let mut opts = options.disown();

		match *format {
			Format::Input(ref format) => {
				let res = avformat_open_input(&mut ps, path.as_ptr(), format.as_ptr() as *mut _, &mut opts);

				Dictionary::own(opts);

				match res {
					0 => Ok(Context::Input(context::Input::wrap(ps))),
					e => Err(Error::from(e)),
				}
			}

			Format::Output(ref format) => {
				match avformat_alloc_output_context2(&mut ps, format.as_ptr(), ptr::null(), path.as_ptr()) {
					0 => match avio_open(&mut (*ps).pb, path.as_ptr(), AVIO_FLAG_WRITE) {
						0 => Ok(Context::Output(context::Output::wrap(ps))),
						e => Err(Error::from(e)),
					},

					e => Err(Error::from(e)),
				}
			}
		}
	}
}

pub fn input(path_or_url: impl AsRef<OsStr>) -> Result<context::Input, Error> {
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);

		match avformat_open_input(&mut ps, path.as_ptr(), ptr::null(), ptr::null_mut()) {
			0 => Ok(context::Input::wrap(ps)),
			e => Err(Error::from(e)),
		}
	}
}

pub fn input_with_dictionary(path_or_url: impl AsRef<OsStr>, options: Dictionary) -> Result<context::Input, Error> {
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);
		let mut opts = options.disown();
		let res = avformat_open_input(&mut ps, path.as_ptr(), ptr::null(), &mut opts);

		Dictionary::own(opts);

		match res {
			0 => Ok(context::Input::wrap(ps)),
			e => Err(Error::from(e)),
		}
	}
}

pub fn input_with_interrupt<P: AsRef<OsStr>>(
	path_or_url: P,
	closure: impl FnMut() -> bool,
) -> Result<context::Input, Error> {
	unsafe {
		let mut ps = avformat_alloc_context();
		let path = from_os_str(path_or_url);
		(*ps).interrupt_callback = interrupt::new(Box::new(closure)).interrupt;

		match avformat_open_input(&mut ps, path.as_ptr(), ptr::null(), ptr::null_mut()) {
			0 => Ok(context::Input::wrap(ps)),
			e => Err(Error::from(e)),
		}
	}
}

pub fn input_with_dictionary_and_interrupt<P: AsRef<OsStr>, F>(
	path_or_url: P,
	format: &str,
	options: Dictionary,
	closure: F,
) -> Result<context::Input, Error>
where
	F: FnMut() -> bool,
{
	unsafe {
		let mut ps = avformat_alloc_context();
		(*ps).interrupt_callback = interrupt::new(Box::new(closure)).interrupt;
		let path = from_os_str(path_or_url);
		let format = CString::new(format).unwrap();

		let input_format = av_find_input_format(format.as_ptr());
		let mut opts = options.disown();
		let res = avformat_open_input(&mut ps, path.as_ptr(), input_format, &mut opts);

		Dictionary::own(opts);

		match res {
			0 => Ok(context::Input::wrap(ps)),
			e => Err(Error::from(e)),
		}
	}
}

pub fn output(path_or_url: impl AsRef<OsStr>) -> Result<context::Output, Error> {
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);

		match avformat_alloc_output_context2(&mut ps, ptr::null(), ptr::null(), path.as_ptr()) {
			0 => match avio_open(&mut (*ps).pb, path.as_ptr(), AVIO_FLAG_WRITE) {
				0 => Ok(context::Output::wrap(ps)),
				e => Err(Error::from(e)),
			},

			e => Err(Error::from(e)),
		}
	}
}

pub fn output_with(path_or_url: impl AsRef<OsStr>, options: Dictionary) -> Result<context::Output, Error> {
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);
		let mut opts = options.disown();

		match avformat_alloc_output_context2(&mut ps, ptr::null(), ptr::null(), path.as_ptr()) {
			0 => {
				let res = avio_open2(&mut (*ps).pb, path.as_ptr(), AVIO_FLAG_WRITE, ptr::null(), &mut opts);

				Dictionary::own(opts);

				match res {
					0 => Ok(context::Output::wrap(ps)),
					e => Err(Error::from(e)),
				}
			}

			e => Err(Error::from(e)),
		}
	}
}

pub fn output_as(path_or_url: impl AsRef<OsStr>, format: format::Output) -> Result<context::Output, Error> {
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);

		match avformat_alloc_output_context2(&mut ps, format.as_ptr(), ptr::null_mut(), path.as_ptr()) {
			0 => match avio_open(&mut (*ps).pb, path.as_ptr(), AVIO_FLAG_WRITE) {
				0 => Ok(context::Output::wrap(ps)),
				e => Err(Error::from(e)),
			},

			e => Err(Error::from(e)),
		}
	}
}

pub fn output_as_with(
	path_or_url: impl AsRef<OsStr>,
	format: format::Output,
	options: Dictionary,
) -> Result<context::Output, Error> {
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);
		let mut opts = options.disown();

		match avformat_alloc_output_context2(&mut ps, format.as_ptr(), ptr::null_mut(), path.as_ptr()) {
			0 => {
				let res = avio_open2(&mut (*ps).pb, path.as_ptr(), AVIO_FLAG_WRITE, ptr::null(), &mut opts);

				Dictionary::own(opts);

				match res {
					0 => Ok(context::Output::wrap(ps)),
					e => Err(Error::from(e)),
				}
			}

			e => Err(Error::from(e)),
		}
	}
}

/// The closure is checked while opening and at FFmpeg's blocking I/O points,
/// the trailer's included; not for muxers that poll it from threads (`fifo`).
pub fn output_with_format_dictionary_and_interrupt<P: AsRef<OsStr>, F>(
	path_or_url: P,
	format: format::Output,
	options: Dictionary,
	closure: F,
) -> Result<context::Output, Error>
where
	F: FnMut() -> bool + Send + 'static,
{
	unsafe {
		let mut ps = ptr::null_mut();
		let path = from_os_str(path_or_url);

		match avformat_alloc_output_context2(&mut ps, format.as_ptr(), ptr::null_mut(), path.as_ptr()) {
			0 => {
				(*ps).interrupt_callback = interrupt::new(Box::new(closure)).interrupt;
				// Wrapped before opening, so a failed open frees the context and the closure.
				let output = context::Output::wrap(ps);
				let mut opts = options.disown();
				let res = avio_open2(
					&mut (*ps).pb,
					path.as_ptr(),
					AVIO_FLAG_WRITE,
					&(*ps).interrupt_callback,
					&mut opts,
				);

				Dictionary::own(opts);

				match res {
					0 => Ok(output),
					e => Err(Error::from(e)),
				}
			}

			e => Err(Error::from(e)),
		}
	}
}

#[cfg(test)]
mod tests {
	use std::{
		net::TcpListener,
		sync::{mpsc, Arc},
		thread,
		time::{Duration, Instant},
	};

	use super::{format::output, output_with_format_dictionary_and_interrupt};
	use crate::{Dictionary, Error};

	fn open_mpegts(url: &str, closure: impl FnMut() -> bool + Send + 'static) -> Result<super::context::Output, Error> {
		let mpegts = output::by_name("mpegts").next().unwrap();
		output_with_format_dictionary_and_interrupt(url, mpegts, Dictionary::new(), closure)
	}

	#[test]
	fn interrupt_ends_an_open_that_waits_for_a_peer() {
		let reservation = TcpListener::bind("127.0.0.1:0").unwrap();
		let url = format!("tcp://{}?listen=1", reservation.local_addr().unwrap());
		drop(reservation);
		let (sender, receiver) = mpsc::channel();

		thread::spawn(move || {
			let started = Instant::now();
			let result = open_mpegts(&url, move || started.elapsed() > Duration::from_millis(200));
			let _ = sender.send(result.err());
		});

		let error = receiver
			.recv_timeout(Duration::from_secs(3))
			.expect("the open ignored the interrupt");
		assert_eq!(error, Some(Error::Exit));
	}

	#[test]
	fn closure_is_freed_with_the_output_and_after_a_failed_open() {
		let file = std::env::temp_dir().join(format!("rust-ffmpeg2-interrupt-{}.ts", std::process::id()));
		let token = Arc::new(());

		let held = token.clone();
		let output =
			open_mpegts(file.to_str().unwrap(), move || Arc::strong_count(&held) == 0).expect("temporary output should open");
		assert_eq!(Arc::strong_count(&token), 2);
		drop(output);
		assert_eq!(Arc::strong_count(&token), 1);

		let held = token.clone();
		let result = open_mpegts("/nonexistent-directory/out.ts", move || Arc::strong_count(&held) == 0);
		assert!(result.is_err());
		assert_eq!(Arc::strong_count(&token), 1);
		let _ = std::fs::remove_file(&file);
	}
}
