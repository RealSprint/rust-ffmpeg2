use std::{fmt, marker::PhantomData, mem, slice};

use libc::{c_int, c_void};

use super::{Flags, Mut, Ref, SideData};
use crate::{ffi::*, format, Error, Rational};

pub struct Packet(AVPacket);

unsafe impl Send for Packet {}
unsafe impl Sync for Packet {}

impl Packet {
	#[inline(always)]
	pub unsafe fn is_empty(&self) -> bool {
		self.0.size == 0
	}
}

impl Packet {
	#[inline]
	pub fn empty() -> Self {
		unsafe {
			let mut pkt: AVPacket = mem::zeroed();

			av_init_packet(&mut pkt);

			Packet(pkt)
		}
	}

	#[inline]
	pub fn new(size: usize) -> Self {
		unsafe {
			let mut pkt: AVPacket = mem::zeroed();

			av_init_packet(&mut pkt);
			av_new_packet(&mut pkt, size as c_int);

			Packet(pkt)
		}
	}

	#[inline]
	pub fn copy(data: &[u8]) -> Self {
		use std::io::Write;

		let mut packet = Packet::new(data.len());
		packet.data_mut().unwrap().write_all(data).unwrap();

		packet
	}

	/// Shrink the payload, leaving it unchanged on error. Prefer [Self::try_shrink].
	#[inline]
	pub fn shrink(&mut self, size: usize) {
		let _ = self.try_shrink(size);
	}

	/// Truncate to `size` bytes. Equal or larger sizes are a no-op.
	pub fn try_shrink(&mut self, size: usize) -> Result<(), Error> {
		if size >= self.size() {
			return Ok(());
		}
		// FFmpeg writes zero padding after the new end, even on shared buffers.
		self.make_writable()?;
		unsafe { av_shrink_packet(&mut self.0, size as c_int) };
		Ok(())
	}

	/// Grow the payload, ignoring errors for compatibility. Prefer [Self::try_grow].
	#[inline]
	pub fn grow(&mut self, size: usize) {
		let _ = self.try_grow(size);
	}

	/// Append zeroed bytes, returning FFmpeg allocation errors without truncating the size.
	pub fn try_grow(&mut self, size: usize) -> Result<(), Error> {
		if size == 0 {
			return Ok(());
		}
		let extra = c_int::try_from(size).map_err(|_| Error::from(-libc::EINVAL))?;
		let old = self.size();
		// av_grow_packet can reuse shared storage when the allocation size
		// (including padding and slack) stays the same.
		self.make_writable()?;
		unsafe {
			let result = av_grow_packet(&mut self.0, extra);
			if result < 0 {
				return Err(Error::from(result));
			}
			// FFmpeg initializes the padding but not the new payload bytes.
			self.0.data.add(old).write_bytes(0, size);
		}
		Ok(())
	}

	/// Ensure that editing the payload cannot change another packet's data.
	#[cfg(feature = "ffmpeg_4_0")]
	pub fn make_writable(&mut self) -> Result<(), Error> {
		// A decoder flush packet must retain its null data pointer.
		if self.0.data.is_null() {
			return Ok(());
		}
		match unsafe { av_packet_make_writable(&mut self.0) } {
			0 => Ok(()),
			e => Err(Error::from(e)),
		}
	}

	// Before FFmpeg 4.0, detach the payload without disturbing packet properties.
	#[cfg(not(feature = "ffmpeg_4_0"))]
	fn make_writable(&mut self) -> Result<(), Error> {
		if self.0.data.is_null() {
			return Ok(());
		}
		unsafe {
			if !self.0.buf.is_null() && av_buffer_is_writable(self.0.buf) != 0 {
				return Ok(());
			}
			let mut copy = Packet::empty();
			let result = av_new_packet(&mut copy.0, self.0.size);
			if result < 0 {
				return Err(Error::from(result));
			}
			if self.0.size > 0 {
				std::ptr::copy_nonoverlapping(self.0.data, copy.0.data, self.size());
			}
			// Both packets have the same size. Dropping copy releases the old buffer.
			mem::swap(&mut self.0.buf, &mut copy.0.buf);
			mem::swap(&mut self.0.data, &mut copy.0.data);
			Ok(())
		}
	}

	#[inline]
	pub fn rescale_ts<S, D>(&mut self, source: S, destination: D)
	where
		S: Into<Rational>,
		D: Into<Rational>,
	{
		unsafe {
			av_packet_rescale_ts(self.as_mut_ptr(), source.into().into(), destination.into().into());
		}
	}

	#[inline]
	pub fn flags(&self) -> Flags {
		Flags::from_bits_truncate(self.0.flags)
	}

	#[inline]
	pub fn set_flags(&mut self, value: Flags) {
		self.0.flags = value.bits();
	}

	#[inline]
	pub fn is_key(&self) -> bool {
		self.flags().contains(Flags::KEY)
	}

	#[inline]
	pub fn is_corrupt(&self) -> bool {
		self.flags().contains(Flags::CORRUPT)
	}

	#[inline]
	pub fn stream(&self) -> usize {
		self.0.stream_index as usize
	}

	#[inline]
	pub fn set_stream(&mut self, index: usize) {
		self.0.stream_index = index as c_int;
	}

	#[inline]
	pub fn time_base(&self) -> Option<Rational> {
		Rational::from(self.0.time_base).non_zero()
	}

	#[inline]
	pub fn set_time_base(&mut self, time_base: Option<impl Into<Rational>>) {
		self.0.time_base = time_base.map(Into::into).unwrap_or(Rational::ZERO).into();
	}

	#[inline]
	pub fn pts(&self) -> Option<i64> {
		match self.0.pts {
			AV_NOPTS_VALUE => None,
			pts => Some(pts as i64),
		}
	}

	#[inline]
	pub fn set_pts(&mut self, value: Option<i64>) {
		self.0.pts = value.unwrap_or(AV_NOPTS_VALUE);
	}

	#[inline]
	pub fn dts(&self) -> Option<i64> {
		match self.0.dts {
			AV_NOPTS_VALUE => None,
			dts => Some(dts as i64),
		}
	}

	#[inline]
	pub fn set_dts(&mut self, value: Option<i64>) {
		self.0.dts = value.unwrap_or(AV_NOPTS_VALUE);
	}

	#[inline]
	pub fn size(&self) -> usize {
		self.0.size as usize
	}

	#[inline]
	pub fn duration(&self) -> Option<i64> {
		match self.0.duration as i64 {
			AV_NOPTS_VALUE => None,
			value => Some(value),
		}
	}

	#[inline]
	pub fn set_duration(&mut self, value: Option<i64>) {
		self.0.duration = value.unwrap_or(AV_NOPTS_VALUE);
	}

	#[inline]
	pub fn position(&self) -> isize {
		self.0.pos as isize
	}

	#[inline]
	pub fn set_position(&mut self, value: isize) {
		self.0.pos = value as i64
	}

	#[inline]
	pub fn side_data(&self) -> SideDataIter<'_> {
		SideDataIter::new(&self.0)
	}

	#[inline]
	pub fn data(&self) -> Option<&[u8]> {
		unsafe {
			if self.0.data.is_null() {
				None
			} else {
				Some(slice::from_raw_parts(self.0.data, self.0.size as usize))
			}
		}
	}

	/// Borrow the payload exclusively, copying shared storage if needed.
	/// Returns None for missing data or if detaching the payload fails.
	#[inline]
	pub fn data_mut(&mut self) -> Option<&mut [u8]> {
		if self.0.data.is_null() {
			return None;
		}
		self.make_writable().ok()?;
		unsafe { Some(slice::from_raw_parts_mut(self.0.data, self.size())) }
	}

	/// Release the current packet before reading, including on EOF or error.
	#[inline]
	pub fn read(&mut self, format: &mut format::context::Input) -> Result<(), Error> {
		unsafe {
			av_packet_unref(self.as_mut_ptr());
			match av_read_frame(format.as_mut_ptr(), self.as_mut_ptr()) {
				0 => Ok(()),
				e => Err(Error::from(e)),
			}
		}
	}

	#[inline]
	pub fn write(&self, format: &mut format::context::Output) -> Result<bool, Error> {
		unsafe {
			if self.is_empty() {
				return Err(Error::InvalidData);
			}

			match av_write_frame(format.as_mut_ptr(), self.as_ptr() as *mut _) {
				1 => Ok(true),
				0 => Ok(false),
				e => Err(Error::from(e)),
			}
		}
	}

	/// Transfer the packet to the muxer. Once submitted, it is empty even
	/// if the muxer returns an error. Write a clone to retain the original.
	#[inline]
	pub fn write_interleaved(&mut self, format: &mut format::context::Output) -> Result<bool, Error> {
		unsafe {
			if self.is_empty() {
				return Err(Error::InvalidData);
			}

			match av_interleaved_write_frame(format.as_mut_ptr(), self.as_mut_ptr()) {
				1 => Ok(true),
				0 => Ok(false),
				e => Err(Error::from(e)),
			}
		}
	}

	#[inline]
	pub fn try_clone(&self) -> Result<Self, Error> {
		unsafe {
			// This doesn't use av_packet_clone, because it masks
			// any av_packet_ref errors by returning a null pointer.

			let mut frame = Packet::empty();

			match av_packet_ref(frame.as_mut_ptr(), self.as_ptr()) {
				0 => Ok(frame),
				e => Err(Error::from(e)),
			}
		}
	}

	#[inline]
	pub fn opaque(&self) -> *mut c_void {
		unsafe { (*self.as_ptr()).opaque }
	}

	#[inline]
	pub fn set_opaque(&mut self, data: *mut c_void) {
		unsafe {
			(*self.as_mut_ptr()).opaque = data;
		}
	}
}

impl Ref for Packet {
	fn as_ptr(&self) -> *const AVPacket {
		&self.0
	}
}

impl Mut for Packet {
	fn as_mut_ptr(&mut self) -> *mut AVPacket {
		&mut self.0
	}
}

impl Drop for Packet {
	fn drop(&mut self) {
		unsafe {
			av_packet_unref(&mut self.0);
		}
	}
}

pub struct SideDataIter<'a> {
	ptr: *const AVPacket,
	cur: c_int,

	_marker: PhantomData<&'a Packet>,
}

impl<'a> SideDataIter<'a> {
	pub fn new(ptr: *const AVPacket) -> Self {
		SideDataIter {
			ptr,
			cur: 0,
			_marker: PhantomData,
		}
	}
}

impl<'a> Iterator for SideDataIter<'a> {
	type Item = SideData<'a>;

	fn next(&mut self) -> Option<<Self as Iterator>::Item> {
		unsafe {
			if self.cur >= (*self.ptr).side_data_elems {
				None
			} else {
				self.cur += 1;
				Some(SideData::wrap((*self.ptr).side_data.offset((self.cur - 1) as isize)))
			}
		}
	}

	fn size_hint(&self) -> (usize, Option<usize>) {
		unsafe {
			let length = (*self.ptr).side_data_elems as usize;

			(length - self.cur as usize, Some(length - self.cur as usize))
		}
	}
}

impl<'a> ExactSizeIterator for SideDataIter<'a> {}

impl Clone for Packet {
	#[inline]
	fn clone(&self) -> Self {
		let mut pkt = Packet::empty();
		pkt.clone_from(self);

		pkt
	}

	#[inline]
	fn clone_from(&mut self, source: &Self) {
		// av_packet_ref requires a clean destination, including opaque_ref.
		unsafe { av_packet_unref(&mut self.0) };
		#[cfg(feature = "ffmpeg_4_0")]
		unsafe {
			av_packet_ref(&mut self.0, &source.0);
		}
		#[cfg(not(feature = "ffmpeg_4_0"))]
		unsafe {
			av_copy_packet(&mut self.0, &source.0);
		}
	}
}

impl fmt::Debug for Packet {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("Packet")
			.field("is_key", &self.is_key())
			.field("size", &self.size())
			.field("stream", &self.stream())
			.field("dts", &self.dts())
			.field("pts", &self.pts())
			.field("duration", &self.duration())
			.field("time_base", &self.time_base())
			.finish()
	}
}
