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
	unsafe { open_input_with_interrupt(path_or_url, ptr::null(), Dictionary::new(), closure) }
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
		let format = CString::new(format).unwrap();
		let input_format = av_find_input_format(format.as_ptr());

		open_input_with_interrupt(path_or_url, input_format, options, closure)
	}
}

/// A null `format` is probed for.
unsafe fn open_input_with_interrupt(
	path_or_url: impl AsRef<OsStr>,
	format: *const AVInputFormat,
	options: Dictionary,
	closure: impl FnMut() -> bool,
) -> Result<context::Input, Error> {
	let path = from_os_str(path_or_url);
	let mut ps = avformat_alloc_context();
	let interrupt = interrupt::new(Box::new(closure)).interrupt;
	(*ps).interrupt_callback = interrupt;

	let mut opts = options.disown();
	let res = avformat_open_input(&mut ps, path.as_ptr(), format, &mut opts);

	Dictionary::own(opts);

	match res {
		0 => Ok(context::Input::wrap(ps)),
		e => {
			// A failed open has already freed the context, but not the closure.
			interrupt::free(interrupt.opaque);
			Err(Error::from(e))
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
		sync::{
			atomic::{AtomicBool, Ordering},
			mpsc, Arc,
		},
		thread,
		time::{Duration, Instant},
	};

	use super::{
		format::output, input_with_dictionary_and_interrupt, input_with_interrupt,
		output_with_format_dictionary_and_interrupt,
	};
	use crate::{Dictionary, Error, Packet};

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

	type OpenInput = fn(&str, Box<dyn FnMut() -> bool>) -> Result<super::context::Input, Error>;

	const INPUT_OPENERS: [OpenInput; 2] = [
		|url, closure| input_with_interrupt(url, closure),
		|url, closure| input_with_dictionary_and_interrupt(url, "wav", Dictionary::new(), closure),
	];

	/// Silence as 8 kHz mono 16-bit PCM, more than an open reads ahead.
	fn wav() -> Vec<u8> {
		const DATA_SIZE: u32 = 512_000;
		let mut wav = Vec::new();
		wav.extend(b"RIFF");
		wav.extend((36 + DATA_SIZE).to_le_bytes());
		wav.extend(b"WAVEfmt ");
		wav.extend(16u32.to_le_bytes());
		wav.extend(1u16.to_le_bytes());
		wav.extend(1u16.to_le_bytes());
		wav.extend(8_000u32.to_le_bytes());
		wav.extend(16_000u32.to_le_bytes());
		wav.extend(2u16.to_le_bytes());
		wav.extend(16u16.to_le_bytes());
		wav.extend(b"data");
		wav.extend(DATA_SIZE.to_le_bytes());
		wav.resize(44 + DATA_SIZE as usize, 0);
		wav
	}

	#[test]
	fn closure_is_freed_with_the_input_and_after_a_failed_open() {
		let directory = std::env::temp_dir();
		let valid = directory.join(format!("rust-ffmpeg2-interrupt-{}.wav", std::process::id()));
		let invalid = directory.join(format!("rust-ffmpeg2-interrupt-{}.txt", std::process::id()));
		std::fs::write(&valid, wav()).unwrap();
		std::fs::write(&invalid, "not a media file").unwrap();

		for open in INPUT_OPENERS {
			let token = Arc::new(());

			let held = token.clone();
			let input = open(valid.to_str().unwrap(), Box::new(move || Arc::strong_count(&held) == 0))
				.expect("temporary input should open");
			assert_eq!(Arc::strong_count(&token), 2);
			drop(input);
			assert_eq!(Arc::strong_count(&token), 1);

			// The first fails before there is any I/O, the second with the file open.
			for url in ["/nonexistent-directory/in.wav", invalid.to_str().unwrap()] {
				let held = token.clone();
				let result = open(url, Box::new(move || Arc::strong_count(&held) == 0));
				assert!(result.is_err());
				assert_eq!(Arc::strong_count(&token), 1, "after failing to open {url}");
			}
		}

		let _ = std::fs::remove_file(&valid);
		let _ = std::fs::remove_file(&invalid);
	}

	#[test]
	fn input_closure_outlives_a_failure_after_the_open() {
		let file = std::env::temp_dir().join(format!("rust-ffmpeg2-interrupted-read-{}.wav", std::process::id()));
		std::fs::write(&file, wav()).unwrap();

		for open in INPUT_OPENERS {
			let interrupted = Arc::new(AtomicBool::new(false));

			let held = interrupted.clone();
			let mut input = open(file.to_str().unwrap(), Box::new(move || held.load(Ordering::Relaxed)))
				.expect("temporary input should open");
			interrupted.store(true, Ordering::Relaxed);
			let error = loop {
				if let Err(error) = Packet::empty().read(&mut input) {
					break error;
				}
			};
			assert_eq!(error, Error::Exit);
			assert_eq!(Arc::strong_count(&interrupted), 2);
			drop(input);
			assert_eq!(Arc::strong_count(&interrupted), 1);
		}

		let _ = std::fs::remove_file(&file);
	}
}
