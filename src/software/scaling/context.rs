use std::ptr;

use libc::c_int;

use super::Flags;
use crate::{ffi::*, frame, util::format, Error};

#[derive(Eq, PartialEq, Copy, Clone, Debug)]
pub struct Definition {
	pub format: format::Pixel,
	pub width: u32,
	pub height: u32,
}

pub struct Context {
	ptr: *mut SwsContext,

	input: Definition,
	output: Definition,
}

unsafe impl Send for Context {}

impl Context {
	#[inline(always)]
	pub unsafe fn as_ptr(&self) -> *const SwsContext {
		self.ptr as *const _
	}

	#[inline(always)]
	pub unsafe fn as_mut_ptr(&mut self) -> *mut SwsContext {
		self.ptr
	}
}

impl Context {
	pub fn get(
		src_format: format::Pixel,
		src_w: u32,
		src_h: u32,
		dst_format: format::Pixel,
		dst_w: u32,
		dst_h: u32,
		flags: Flags,
	) -> Result<Self, Error> {
		unsafe {
			let ptr = sws_getContext(
				src_w as c_int,
				src_h as c_int,
				src_format.into(),
				dst_w as c_int,
				dst_h as c_int,
				dst_format.into(),
				flags.bits(),
				ptr::null_mut(),
				ptr::null_mut(),
				ptr::null_mut(),
			);

			if !ptr.is_null() {
				Ok(Context {
					ptr,

					input: Definition {
						format: src_format,
						width: src_w,
						height: src_h,
					},

					output: Definition {
						format: dst_format,
						width: dst_w,
						height: dst_h,
					},
				})
			}
			else {
				Err(Error::InvalidData)
			}
		}
	}

	pub fn cached(
		&mut self,
		src_format: format::Pixel,
		src_w: u32,
		src_h: u32,
		dst_format: format::Pixel,
		dst_w: u32,
		dst_h: u32,
		flags: Flags,
	) {
		self.input = Definition {
			format: src_format,
			width: src_w,
			height: src_h,
		};

		self.output = Definition {
			format: dst_format,
			width: dst_w,
			height: dst_h,
		};

		unsafe {
			self.ptr = sws_getCachedContext(
				self.as_mut_ptr(),
				src_w as c_int,
				src_h as c_int,
				src_format.into(),
				dst_w as c_int,
				dst_h as c_int,
				dst_format.into(),
				flags.bits(),
				ptr::null_mut(),
				ptr::null_mut(),
				ptr::null(),
			);
		}
	}

	#[inline]
	pub fn input(&self) -> &Definition {
		&self.input
	}

	#[inline]
	pub fn output(&self) -> &Definition {
		&self.output
	}

	pub fn run(&mut self, input: &frame::Video, output: &mut frame::Video) -> Result<(), Error> {
		if input.format() != self.input.format || input.width() != self.input.width || input.height() != self.input.height {
			return Err(Error::InputChanged);
		}

		if !output.is_empty()
			&& (output.format() != self.output.format
				|| output.width() != self.output.width
				|| output.height() != self.output.height)
		{
			return Err(Error::OutputChanged);
		}

		unsafe {
			// Scaling overwrites every pixel. Keep output properties but avoid
			// copying the previous picture when the graph still references it.
			// Memory without a reference count belongs to the caller: write into it.
			let shared = !(*output.as_ptr()).buf[0].is_null() && av_frame_is_writable(output.as_mut_ptr()) == 0;
			if output.is_empty() || shared {
				let mut next = frame::Video(frame::Frame::try_empty()?);
				next.set_format(self.output.format);
				next.set_width(self.output.width);
				next.set_height(self.output.height);
				let result = av_frame_get_buffer(next.as_mut_ptr(), 32);
				if result < 0 {
					return Err(Error::from(result));
				}
				let result = av_frame_copy_props(next.as_mut_ptr(), output.as_ptr());
				if result < 0 {
					return Err(Error::from(result));
				}
				output.replace_with(next.0);
			}
			let result = sws_scale(
				self.as_mut_ptr(),
				(*input.as_ptr()).data.as_ptr() as *const *const _,
				(*input.as_ptr()).linesize.as_ptr() as *const _,
				0,
				self.input.height as c_int,
				(*output.as_mut_ptr()).data.as_ptr() as *const *mut _,
				(*output.as_mut_ptr()).linesize.as_ptr() as *mut _,
			);
			if result < 0 {
				return Err(Error::from(result));
			}
		}

		Ok(())
	}
}

impl Drop for Context {
	fn drop(&mut self) {
		unsafe {
			sws_freeContext(self.as_mut_ptr());
		}
	}
}
