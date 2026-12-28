pub mod side_data;
pub use self::side_data::SideData;

pub mod video;
pub use self::video::Video;

pub mod audio;
pub use self::audio::Audio;

pub mod flag;

pub use self::flag::Flags;
use crate::{ffi::*, Dictionary, DictionaryRef, Error, Rational};

#[derive(PartialEq, Eq, Copy, Clone, Debug)]
pub struct Packet {
	pub duration: i64,
	pub position: i64,
	pub size: usize,

	pub pts: i64,
	pub dts: i64,
}

#[derive(PartialEq, Eq)]
pub struct Frame {
	ptr: *mut AVFrame,

	_own: bool,
}

unsafe impl Send for Frame {}
unsafe impl Sync for Frame {}

impl Frame {
	#[inline(always)]
	pub unsafe fn wrap(ptr: *mut AVFrame) -> Self {
		Frame { ptr, _own: false }
	}

	#[inline(always)]
	pub fn empty() -> Self {
		Self::try_empty().expect("cannot allocate frame")
	}

	pub(crate) fn try_empty() -> Result<Self, Error> {
		let ptr = unsafe { av_frame_alloc() };
		if ptr.is_null() {
			return Err(Error::from(-libc::ENOMEM));
		}
		Ok(Frame { ptr, _own: true })
	}

	#[inline(always)]
	pub fn as_ptr(&self) -> *const AVFrame {
		self.ptr as *const _
	}

	#[inline(always)]
	pub fn as_mut_ptr(&mut self) -> *mut AVFrame {
		self.ptr
	}

	#[inline(always)]
	pub fn is_empty(&self) -> bool {
		unsafe { (*self.as_ptr()).data[0].is_null() }
	}
}

impl Frame {
	#[inline]
	pub fn is_key(&self) -> bool {
		// FFmpeg 7.0 replaced AVFrame.key_frame with a bit in AVFrame.flags.
		#[cfg(feature = "ffmpeg_7_0")]
		unsafe {
			((*self.as_ptr()).flags & AV_FRAME_FLAG_KEY) != 0
		}
		#[cfg(not(feature = "ffmpeg_7_0"))]
		unsafe {
			(*self.as_ptr()).key_frame == 1
		}
	}

	#[inline]
	pub fn is_corrupt(&self) -> bool {
		self.flags().contains(Flags::CORRUPT)
	}

	#[inline]
	pub fn packet(&self) -> Packet {
		// FFmpeg 7.0 renamed AVFrame.pkt_duration to duration, and removed
		// pkt_pos and pkt_size with no replacement. -1 is the value FFmpeg
		// itself used for an unknown position; size is reported as 0.
		#[cfg(feature = "ffmpeg_7_0")]
		unsafe {
			Packet {
				duration: (*self.as_ptr()).duration,
				position: -1,
				size: 0,

				pts: (*self.as_ptr()).pts,
				dts: (*self.as_ptr()).pkt_dts,
			}
		}

		#[cfg(all(feature = "ffmpeg_3_2", not(feature = "ffmpeg_7_0")))]
		unsafe {
			Packet {
				duration: (*self.as_ptr()).pkt_duration as i64,
				position: (*self.as_ptr()).pkt_pos as i64,
				size: (*self.as_ptr()).pkt_size as usize,

				pts: (*self.as_ptr()).pts,
				dts: (*self.as_ptr()).pkt_dts,
			}
		}

		#[cfg(not(feature = "ffmpeg_3_2"))]
		unsafe {
			Packet {
				duration: (*self.as_ptr()).pkt_duration as i64,
				position: (*self.as_ptr()).pkt_pos as i64,
				size: (*self.as_ptr()).pkt_size as usize,

				pts: (*self.as_ptr()).pkt_pts,
				dts: (*self.as_ptr()).pkt_dts,
			}
		}
	}

	#[inline]
	pub fn time_base(&self) -> Option<Rational> {
		unsafe { Rational::from((*self.as_ptr()).time_base).non_zero() }
	}

	#[inline]
	pub fn set_time_base(&mut self, time_base: Option<impl Into<Rational>>) {
		unsafe {
			(*self.as_mut_ptr()).time_base = time_base.map(Into::into).unwrap_or(Rational::ZERO).into();
		}
	}

	#[inline]
	pub fn pts(&self) -> Option<i64> {
		unsafe {
			match (*self.as_ptr()).pts {
				AV_NOPTS_VALUE => None,
				pts => Some(pts as i64),
			}
		}
	}

	#[inline]
	pub fn set_pts(&mut self, value: Option<i64>) {
		unsafe {
			(*self.as_mut_ptr()).pts = value.unwrap_or(AV_NOPTS_VALUE);
		}
	}

	#[inline]
	pub fn timestamp(&self) -> Option<i64> {
		unsafe {
			match (*self.as_ptr()).best_effort_timestamp {
				AV_NOPTS_VALUE => None,
				t => Some(t as i64),
			}
		}
	}

	#[inline]
	#[cfg(feature = "ffmpeg_6_0")]
	pub fn duration(&self) -> Option<i64> {
		unsafe {
			match (*self.as_ptr()).duration {
				0 => None,
				d => Some(d),
			}
		}
	}

	#[inline]
	#[cfg(feature = "ffmpeg_6_0")]
	pub fn set_duration(&mut self, value: Option<i64>) {
		unsafe {
			(*self.as_mut_ptr()).duration = value.unwrap_or(0);
		}
	}

	#[inline]
	pub fn quality(&self) -> usize {
		unsafe { (*self.as_ptr()).quality as usize }
	}

	#[inline]
	pub fn flags(&self) -> Flags {
		unsafe { Flags::from_bits_truncate((*self.as_ptr()).flags) }
	}

	#[inline]
	pub fn metadata(&self) -> DictionaryRef<'_> {
		unsafe { DictionaryRef::wrap((*self.as_ptr()).metadata) }
	}

	#[inline]
	pub fn set_metadata(&mut self, value: Dictionary) {
		unsafe {
			(*self.as_mut_ptr()).metadata = value.disown();
		}
	}

	/// Iterate in frame order, including multiple entries of the same kind.
	/// Payloads can outlive the iterator while the frame remains borrowed.
	///
	/// ```
	/// # #[cfg(feature = "ffmpeg_4_4")]
	/// fn uuids(frame: &ffmpeg::Frame) -> Vec<&[u8]> {
	///     frame.side_data_iter()
	///         .filter(|side| side.kind() == ffmpeg::frame::side_data::Type::SeiUnregistered)
	///         .map(|side| side.data())
	///         .filter(|bytes| bytes.len() >= 16)
	///         .collect()
	/// }
	/// ```
	pub fn side_data_iter(&self) -> impl Iterator<Item = SideData<'_>> {
		// The frame owns the array and entries for the entire shared borrow.
		let frame = unsafe { &*self.as_ptr() };
		(0..frame.nb_side_data).filter_map(move |index| unsafe {
			if frame.side_data.is_null() {
				return None;
			}
			let ptr = *frame.side_data.add(index as usize);
			(!ptr.is_null()).then(|| SideData::wrap(ptr))
		})
	}

	#[inline]
	pub fn side_data(&self, kind: side_data::Type) -> Option<SideData<'_>> {
		unsafe {
			let ptr = av_frame_get_side_data(self.as_ptr(), kind.into());

			if ptr.is_null() {
				None
			} else {
				Some(SideData::wrap(ptr))
			}
		}
	}

	#[inline]
	pub fn new_side_data(&mut self, kind: side_data::Type, size: usize) -> Option<SideData<'_>> {
		unsafe {
			#[cfg(feature = "ffmpeg_5_0")]
			let size = size as libc::size_t;
			#[cfg(not(feature = "ffmpeg_5_0"))]
			let size = libc::c_int::try_from(size).ok()?;

			let ptr = av_frame_new_side_data(self.as_mut_ptr(), kind.into(), size);
			if ptr.is_null() {
				return None;
			}
			// SideData::data exposes the new allocation as initialized bytes.
			if size != 0 {
				(*ptr).data.write_bytes(0, size as usize);
			}
			Some(SideData::wrap(ptr))
		}
	}

	#[inline]
	pub fn remove_side_data(&mut self, kind: side_data::Type) {
		unsafe {
			av_frame_remove_side_data(self.as_mut_ptr(), kind.into());
		}
	}

	#[inline]
	pub fn is_writable(&mut self) -> Result<(), Error> {
		unsafe {
			match av_frame_is_writable(self.as_mut_ptr()) {
				0 => Ok(()),
				e => Err(Error::from(e)),
			}
		}
	}

	#[inline]
	pub fn make_writable(&mut self) -> Result<(), Error> {
		unsafe {
			match av_frame_make_writable(self.as_mut_ptr()) {
				0 => Ok(()),
				e => Err(Error::from(e)),
			}
		}
	}

	// Preserve the AVFrame address, including when wrapping a caller-owned frame.
	pub(crate) fn replace_with(&mut self, mut next: Frame) {
		unsafe {
			av_frame_unref(self.as_mut_ptr());
			av_frame_move_ref(self.as_mut_ptr(), next.as_mut_ptr());
		}
	}

	// Detach shared buffers before a write. Memory without a reference count
	// belongs to the caller, who expects writes to land there.
	pub(crate) fn detach_shared(&mut self) -> Result<(), Error> {
		if unsafe { (*self.as_ptr()).buf[0].is_null() } {
			return Ok(());
		}
		self.make_writable()
	}

	#[inline]
	pub fn try_clone(&self) -> Result<Self, Error> {
		let mut frame = Frame::try_empty()?;
		unsafe {
			let (dst, src) = (frame.as_mut_ptr(), self.as_ptr());
			let result = if self.is_empty() && (*src).buf[0].is_null() {
				// av_frame_ref tries to allocate pixels/samples for an empty frame.
				// Copy its layout explicitly, since copy_props skips layout fields.
				(*dst).format = (*src).format;
				(*dst).width = (*src).width;
				(*dst).height = (*src).height;
				(*dst).nb_samples = (*src).nb_samples;
				#[cfg(feature = "ffmpeg_5_1")]
				{
					let result = av_channel_layout_copy(&mut (*dst).ch_layout, &(*src).ch_layout);
					if result < 0 {
						return Err(Error::from(result));
					}
				}
				#[cfg(not(feature = "ffmpeg_7_0"))]
				{
					(*dst).channels = (*src).channels;
					(*dst).channel_layout = (*src).channel_layout;
				}
				av_frame_copy_props(dst, src)
			} else {
				av_frame_ref(dst, src)
			};
			if result < 0 {
				return Err(Error::from(result));
			}
		}
		Ok(frame)
	}

	/// Replace this frame with an independent copy of the source payload and
	/// its properties. This releases the old frame and leaves any
	/// caller-owned storage untouched. On error the destination is unchanged.
	///
	/// Hardware copies may require an available surface and backend support.
	/// Use `source.try_clone()` to share a surface without copying it.
	pub fn try_deep_clone(&mut self, source: &Self) -> Result<(), Error> {
		let mut copy = source.try_clone()?;
		let frame = unsafe { &*copy.as_ptr() };
		// Hardware surfaces can use data[3] alone. A zero-sample audio
		// frame has no payload to copy and cannot be made writable.
		if !frame.buf[0].is_null() && (frame.width > 0 || frame.nb_samples > 0) {
			copy.make_writable()?;
		}
		self.replace_with(copy);
		Ok(())
	}
}

impl Clone for Frame {
	#[inline]
	fn clone(&self) -> Self {
		self.try_clone().expect("cannot clone frame")
	}

	/// # Panics
	/// Panics if creating the frame reference fails. Use `source.try_clone()`
	/// to handle allocation errors.
	#[inline]
	fn clone_from(&mut self, source: &Self) {
		// Create the complete reference before releasing the old one. This
		// replaces dimensions, buffers, side data and opaque_ref together.
		self.replace_with(source.clone());
	}
}

impl Drop for Frame {
	#[inline]
	fn drop(&mut self) {
		unsafe {
			if self._own {
				av_frame_free(&mut self.as_mut_ptr());
			}
		}
	}
}
