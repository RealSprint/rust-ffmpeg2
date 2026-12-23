use std::ptr;

use super::Context;
use crate::{ffi::*, Error, Frame};

pub struct Source<'a> {
	ctx: &'a mut Context<'a>,
}

impl<'a> Source<'a> {
	pub unsafe fn wrap<'b>(ctx: &'b mut Context<'b>) -> Source<'b> {
		Source { ctx }
	}
}

impl<'a> Source<'a> {
	pub fn failed_requests(&self) -> usize {
		unsafe { av_buffersrc_get_nb_failed_requests(self.ctx.as_ptr() as *mut _) as usize }
	}

	/// Submit a frame while retaining the caller's reference. FFmpeg shares
	/// reference-counted buffers and copies unreferenced data. Holding the frame
	/// while pulling output can force a filter to copy the entire picture before
	/// modifying it. Drop it before pulling if possible, or use [Self::add_owned].
	pub fn add(&mut self, frame: &Frame) -> Result<(), Error> {
		unsafe {
			// Keep the frame and any borrowed side data alive for the caller.
			match av_buffersrc_write_frame(self.ctx.as_mut_ptr(), frame.as_ptr()) {
				0 => Ok(()),
				e => Err(Error::from(e)),
			}
		}
	}

	/// Hand a frame to the graph without retaining a caller reference.
	/// Consumes the frame even on error. Use [Self::add] to keep it for retries.
	pub fn add_owned(&mut self, frame: impl Into<Frame>) -> Result<(), Error> {
		let mut frame = frame.into();
		// FFmpeg takes the references on success. On error the local frame
		// still owns them and releases them on drop.
		match unsafe { av_buffersrc_add_frame(self.ctx.as_mut_ptr(), frame.as_mut_ptr()) } {
			0 => Ok(()),
			e => Err(Error::from(e)),
		}
	}

	pub fn flush(&mut self) -> Result<(), Error> {
		unsafe { self.add(&Frame::wrap(ptr::null_mut())) }
	}

	pub fn close(&mut self, pts: i64) -> Result<(), Error> {
		unsafe {
			match av_buffersrc_close(self.ctx.as_mut_ptr(), pts, 0) {
				0 => Ok(()),
				e => Err(Error::from(e)),
			}
		}
	}
}
