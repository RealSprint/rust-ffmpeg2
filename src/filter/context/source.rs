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

	/// Transfer a reference-counted frame to the graph, leaving it empty on
	/// success. FFmpeg copies non-reference-counted data. To retain a frame,
	/// submit a mutable clone instead.
	pub fn add(&mut self, frame: &mut Frame) -> Result<(), Error> {
		match unsafe { av_buffersrc_add_frame(self.ctx.as_mut_ptr(), frame.as_mut_ptr()) } {
			0 => Ok(()),
			e => Err(Error::from(e)),
		}
	}

	pub fn flush(&mut self) -> Result<(), Error> {
		match unsafe { av_buffersrc_add_frame(self.ctx.as_mut_ptr(), ptr::null_mut()) } {
			0 => Ok(()),
			e => Err(Error::from(e)),
		}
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
