use std::ptr;

use libc::c_int;

use super::Delay;
use crate::{ffi::*, frame, util::format, ChannelLayout, Error};

#[derive(Clone)]
pub struct Definition {
	pub format: format::Sample,
	pub channel_layout: ChannelLayout,
	pub rate: u32,
}

pub struct Context {
	ptr: *mut SwrContext,

	input: Definition,
	output: Definition,
}

unsafe impl Send for Context {}

impl Context {
	#[doc(hidden)]
	pub unsafe fn as_ptr(&self) -> *const SwrContext {
		self.ptr as *const _
	}

	#[doc(hidden)]
	pub unsafe fn as_mut_ptr(&mut self) -> *mut SwrContext {
		self.ptr
	}
}

impl Context {
	/// Create a resampler with the given definitions.
	pub fn get(
		src_format: format::Sample,
		mut src_channel_layout: ChannelLayout,
		src_rate: u32,
		dst_format: format::Sample,
		mut dst_channel_layout: ChannelLayout,
		dst_rate: u32,
	) -> Result<Self, Error> {
		unsafe {
			let mut ctx = ptr::null_mut::<SwrContext>();

			#[cfg(not(feature = "ffmpeg_5_1"))]
			{
				ctx = swr_alloc_set_opts(
					ptr::null_mut(),
					dst_channel_layout.bits() as i64,
					dst_format.into(),
					dst_rate as c_int,
					src_channel_layout.bits() as i64,
					src_format.into(),
					src_rate as c_int,
					0,
					ptr::null_mut(),
				);
			}

			#[cfg(feature = "ffmpeg_5_1")]
			{
				swr_alloc_set_opts2(
					&mut ctx as *mut _,
					dst_channel_layout.as_mut_ptr(),
					dst_format.into(),
					dst_rate as c_int,
					src_channel_layout.as_mut_ptr(),
					src_format.into(),
					src_rate as c_int,
					0,
					ptr::null_mut(),
				);
			}

			if !ctx.is_null() {
				match swr_init(ctx) {
					e if e < 0 => Err(Error::from(e)),

					_ => Ok(Context {
						ptr: ctx,

						input: Definition {
							format: src_format,
							channel_layout: src_channel_layout,
							rate: src_rate,
						},

						output: Definition {
							format: dst_format,
							channel_layout: dst_channel_layout,
							rate: dst_rate,
						},
					}),
				}
			} else {
				Err(Error::InvalidData)
			}
		}
	}

	/// Get the input definition.
	pub fn input(&self) -> &Definition {
		&self.input
	}

	/// Get the output definition.
	pub fn output(&self) -> &Definition {
		&self.output
	}

	/// Get the remaining delay.
	pub fn delay(&self) -> Option<Delay> {
		unsafe {
			match swr_get_delay(self.as_ptr() as *mut _, 1) {
				0 => None,
				_ => Some(Delay::from(self)),
			}
		}
	}

	/// Convert into the supplied buffer, or allocate space for the input
	/// sample count if empty. FFmpeg buffers excess samples for later calls.
	/// When reusing a populated frame its sample count is the output limit.
	pub fn run(&mut self, input: &frame::Audio, output: &mut frame::Audio) -> Result<Option<Delay>, Error> {
		self.convert(Some(input), output)
	}

	/// Drain buffered samples into the supplied output.
	pub fn flush(&mut self, output: &mut frame::Audio) -> Result<Option<Delay>, Error> {
		self.convert(None, output)
	}

	fn convert(&mut self, input: Option<&frame::Audio>, output: &mut frame::Audio) -> Result<Option<Delay>, Error> {
		// A zero-sample result cannot be made writable by av_frame_make_writable.
		if !output.is_empty() && output.samples() == 0 {
			unsafe { av_frame_unref(output.as_mut_ptr()) };
		}
		output.set_rate(self.output.rate);
		if output.is_empty() {
			output.set_format(self.output.format);
			output.set_channel_layout(self.output.channel_layout.clone());
			if let Some(input) = input {
				output.set_samples(input.samples());
				let result = unsafe { av_frame_get_buffer(output.as_mut_ptr(), 0) };
				if result < 0 {
					return Err(Error::from(result));
				}
			}
		} else {
			output.detach_shared()?;
		}
		unsafe {
			let input = input.map_or(ptr::null(), |frame| frame.as_ptr());
			match swr_convert_frame(self.as_mut_ptr(), output.as_mut_ptr(), input) {
				0 => Ok(self.delay()),
				e => Err(Error::from(e)),
			}
		}
	}
}

impl Drop for Context {
	fn drop(&mut self) {
		unsafe {
			swr_free(&mut self.as_mut_ptr());
		}
	}
}
