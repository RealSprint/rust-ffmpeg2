use std::{
	mem,
	ops::{Deref, DerefMut},
	slice,
};

use libc::c_int;

use super::Frame;
use crate::{ffi::*, util::format, ChannelLayout};

#[derive(PartialEq, Eq)]
pub struct Audio(pub Frame);

impl Audio {
	#[inline(always)]
	pub unsafe fn wrap(ptr: *mut AVFrame) -> Self {
		Audio(Frame::wrap(ptr))
	}

	#[inline]
	pub fn alloc(&mut self, format: format::Sample, samples: usize, layout: ChannelLayout) {
		unsafe {
			self.set_format(format);
			self.set_samples(samples);
			self.set_channel_layout(layout);

			av_frame_get_buffer(self.as_mut_ptr(), 0);
		}
	}
}

impl Audio {
	#[inline(always)]
	pub fn empty() -> Self {
		Audio(Frame::empty())
	}

	#[inline]
	pub fn new(format: format::Sample, samples: usize, layout: ChannelLayout) -> Self {
		let mut frame = Audio::empty();
		frame.alloc(format, samples, layout);

		frame
	}

	#[inline]
	pub fn format(&self) -> format::Sample {
		unsafe {
			if (*self.as_ptr()).format == -1 {
				format::Sample::None
			} else {
				format::Sample::from(mem::transmute::<_, AVSampleFormat>((*self.as_ptr()).format))
			}
		}
	}

	#[inline]
	pub fn set_format(&mut self, value: format::Sample) {
		unsafe {
			(*self.as_mut_ptr()).format = mem::transmute::<AVSampleFormat, c_int>(value.into());
		}
	}

	#[inline]
	pub fn channel_layout(&self) -> ChannelLayout {
		unsafe { ChannelLayout::from((*self.as_ptr()).ch_layout) }
	}

	#[inline]
	pub fn set_channel_layout(&mut self, value: ChannelLayout) {
		unsafe {
			(*self.as_mut_ptr()).ch_layout = value.into();
		}
	}

	#[inline]
	pub fn channels(&self) -> u16 {
		// FFmpeg 7.0 removed the legacy `channels` field; ch_layout is authoritative.
		#[cfg(feature = "ffmpeg_7_0")]
		unsafe {
			(*self.as_ptr()).ch_layout.nb_channels as u16
		}
		#[cfg(not(feature = "ffmpeg_7_0"))]
		unsafe {
			(*self.as_ptr()).channels as u16
		}
	}

	#[inline]
	pub fn set_channels(&mut self, value: u16) {
		// FFmpeg 7.0 removed the legacy `channels` field; ch_layout is authoritative.
		#[cfg(feature = "ffmpeg_7_0")]
		unsafe {
			set_layout_channels(&mut (*self.as_mut_ptr()).ch_layout, i32::from(value));
		}
		#[cfg(not(feature = "ffmpeg_7_0"))]
		unsafe {
			(*self.as_mut_ptr()).channels = i32::from(value);
		}
	}

	#[inline]
	pub fn sample_rate(&self) -> u32 {
		unsafe { (*self.as_ptr()).sample_rate as u32 }
	}

	#[inline]
	pub fn set_rate(&mut self, value: u32) {
		unsafe {
			(*self.as_mut_ptr()).sample_rate = value as i32;
		}
	}

	#[inline]
	pub fn samples(&self) -> usize {
		unsafe { (*self.as_ptr()).nb_samples as usize }
	}

	#[inline]
	pub fn set_samples(&mut self, value: usize) {
		unsafe {
			(*self.as_mut_ptr()).nb_samples = value as c_int;
		}
	}

	#[inline]
	pub fn is_planar(&self) -> bool {
		self.format().is_planar()
	}

	#[inline]
	pub fn is_packed(&self) -> bool {
		self.format().is_packed()
	}

	#[inline]
	pub fn planes(&self) -> usize {
		unsafe {
			if (*self.as_ptr()).linesize[0] == 0 {
				return 0;
			}
		}

		if self.is_packed() {
			1
		} else {
			self.channels() as usize
		}
	}

	#[inline]
	pub fn plane<T: Sample>(&self, index: usize) -> &[T] {
		if index >= self.planes() {
			panic!("out of bounds");
		}

		if !<T as Sample>::is_valid(self.format(), self.channels()) {
			panic!("unsupported type");
		}

		let len = if self.is_packed() {
			self.samples() * self.channels() as usize
		} else {
			self.samples()
		};
		unsafe { slice::from_raw_parts((*self.as_ptr()).data[index] as *const T, len) }
	}

	/// Detaches shared buffers before returning a mutable slice.
	///
	/// # Panics
	/// Panics on invalid access or if FFmpeg cannot make the frame writable.
	/// Call `make_writable()` first to handle allocation errors.
	#[inline]
	pub fn plane_mut<T: Sample>(&mut self, index: usize) -> &mut [T] {
		if index >= self.planes() {
			panic!("out of bounds");
		}

		if !<T as Sample>::is_valid(self.format(), self.channels()) {
			panic!("unsupported type");
		}

		let len = if self.is_packed() {
			self.samples() * self.channels() as usize
		} else {
			self.samples()
		};
		if len == 0 {
			return &mut [];
		}
		self.detach_shared().expect("cannot make frame writable");
		unsafe { slice::from_raw_parts_mut((*self.as_mut_ptr()).data[index] as *mut T, len) }
	}

	// FFmpeg stores the allocated capacity (including padding) in linesize[0]
	// for every audio plane. Only the returned samples are initialized.
	fn data_len(&self, index: usize) -> usize {
		assert!(index < self.planes(), "out of bounds");
		let channels = if self.is_packed() { self.channels() as usize } else { 1 };
		let bytes = self.samples() * self.format().bytes() * channels;
		bytes.min(unsafe { (*self.as_ptr()).linesize[0] as usize })
	}

	#[inline]
	pub fn data(&self, index: usize) -> &[u8] {
		let len = self.data_len(index);
		unsafe { slice::from_raw_parts((*self.as_ptr()).data[index], len) }
	}

	/// Detaches shared buffers before returning a mutable slice.
	///
	/// # Panics
	/// Panics on invalid access or if FFmpeg cannot make the frame writable.
	/// Call `make_writable()` first to handle allocation errors.
	#[inline]
	pub fn data_mut(&mut self, index: usize) -> &mut [u8] {
		let len = self.data_len(index);
		if len == 0 {
			return &mut [];
		}
		self.detach_shared().expect("cannot make frame writable");
		unsafe { slice::from_raw_parts_mut((*self.as_mut_ptr()).data[index], len) }
	}
}

impl Deref for Audio {
	type Target = Frame;

	fn deref(&self) -> &<Self as Deref>::Target {
		&self.0
	}
}

impl DerefMut for Audio {
	fn deref_mut(&mut self) -> &mut <Self as Deref>::Target {
		&mut self.0
	}
}

impl ::std::fmt::Debug for Audio {
	fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> Result<(), ::std::fmt::Error> {
		f.write_str("ffmpeg::frame::Audio { ")?;
		f.write_str(&format!("format: {:?}, ", self.format()))?;
		f.write_str(&format!("channels: {:?}, ", self.channels()))?;
		f.write_str(&format!("sample_rate: {:?}, ", self.sample_rate()))?;
		f.write_str(&format!("samples: {:?} ", self.samples()))?;
		f.write_str("}")
	}
}

impl Clone for Audio {
	fn clone(&self) -> Self {
		Self(self.0.clone())
	}

	/// # Panics
	/// Panics if creating the frame reference fails. Use `source.try_clone()`
	/// to handle allocation errors.
	fn clone_from(&mut self, source: &Self) {
		self.0.clone_from(&source.0);
	}
}

impl From<Frame> for Audio {
	fn from(frame: Frame) -> Self {
		Audio(frame)
	}
}

pub unsafe trait Sample {
	fn is_valid(format: format::Sample, channels: u16) -> bool;
}

unsafe impl Sample for u8 {
	#[inline(always)]
	fn is_valid(format: format::Sample, _channels: u16) -> bool {
		matches!(format, format::Sample::U8(..))
	}
}

unsafe impl Sample for (u8, u8) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 2 && format == format::Sample::U8(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (u8, u8, u8) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 3 && format == format::Sample::U8(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (u8, u8, u8, u8) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 4 && format == format::Sample::U8(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (u8, u8, u8, u8, u8) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 5 && format == format::Sample::U8(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (u8, u8, u8, u8, u8, u8) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 6 && format == format::Sample::U8(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (u8, u8, u8, u8, u8, u8, u8) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 7 && format == format::Sample::U8(format::sample::Type::Packed)
	}
}

unsafe impl Sample for i16 {
	#[inline(always)]
	fn is_valid(format: format::Sample, _channels: u16) -> bool {
		matches!(format, format::Sample::I16(..))
	}
}

unsafe impl Sample for (i16, i16) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 2 && format == format::Sample::I16(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i16, i16, i16) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 3 && format == format::Sample::I16(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i16, i16, i16, i16) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 4 && format == format::Sample::I16(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i16, i16, i16, i16, i16) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 5 && format == format::Sample::I16(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i16, i16, i16, i16, i16, i16) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 6 && format == format::Sample::I16(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i16, i16, i16, i16, i16, i16, i16) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 7 && format == format::Sample::I16(format::sample::Type::Packed)
	}
}

unsafe impl Sample for i32 {
	#[inline(always)]
	fn is_valid(format: format::Sample, _channels: u16) -> bool {
		matches!(format, format::Sample::I32(..))
	}
}

unsafe impl Sample for (i32, i32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 2 && format == format::Sample::I32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i32, i32, i32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 3 && format == format::Sample::I32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i32, i32, i32, i32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 4 && format == format::Sample::I32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i32, i32, i32, i32, i32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 5 && format == format::Sample::I32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i32, i32, i32, i32, i32, i32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 6 && format == format::Sample::I32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (i32, i32, i32, i32, i32, i32, i32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 7 && format == format::Sample::I32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for f32 {
	#[inline(always)]
	fn is_valid(format: format::Sample, _channels: u16) -> bool {
		matches!(format, format::Sample::F32(..))
	}
}

unsafe impl Sample for (f32, f32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 2 && format == format::Sample::F32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f32, f32, f32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 3 && format == format::Sample::F32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f32, f32, f32, f32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 4 && format == format::Sample::F32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f32, f32, f32, f32, f32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 5 && format == format::Sample::F32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f32, f32, f32, f32, f32, f32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 6 && format == format::Sample::F32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f32, f32, f32, f32, f32, f32, f32) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 7 && format == format::Sample::F32(format::sample::Type::Packed)
	}
}

unsafe impl Sample for f64 {
	#[inline(always)]
	fn is_valid(format: format::Sample, _channels: u16) -> bool {
		matches!(format, format::Sample::F64(..))
	}
}

unsafe impl Sample for (f64, f64) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 2 && format == format::Sample::F64(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f64, f64, f64) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 3 && format == format::Sample::F64(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f64, f64, f64, f64) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 4 && format == format::Sample::F64(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f64, f64, f64, f64, f64) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 5 && format == format::Sample::F64(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f64, f64, f64, f64, f64, f64) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 6 && format == format::Sample::F64(format::sample::Type::Packed)
	}
}

unsafe impl Sample for (f64, f64, f64, f64, f64, f64, f64) {
	#[inline(always)]
	fn is_valid(format: format::Sample, channels: u16) -> bool {
		channels == 7 && format == format::Sample::F64(format::sample::Type::Packed)
	}
}

/// Gives `layout` `channels` channels. A layout that already has that many is
/// kept; any other is replaced by FFmpeg's default layout for the count. Only
/// changing `nb_channels` would leave a native mask that disagrees with it, or a
/// custom map shorter than it, which readers of the map then overrun.
#[cfg(feature = "ffmpeg_7_0")]
pub(crate) unsafe fn set_layout_channels(layout: *mut AVChannelLayout, channels: c_int) {
	if (*layout).nb_channels == channels {
		return;
	}

	av_channel_layout_uninit(layout);
	av_channel_layout_default(layout, channels);
}

#[cfg(all(test, feature = "ffmpeg_7_0"))]
mod tests {
	use super::Audio;
	use crate::{channel_layout::CustomChannel, Channel, ChannelLayout};

	#[test]
	fn set_channels_keeps_a_layout_with_that_count() {
		let mut frame = Audio::empty();
		frame.set_channel_layout(ChannelLayout::STEREO);
		frame.set_channels(2);
		assert_eq!(frame.channel_layout(), ChannelLayout::STEREO);
	}

	#[test]
	fn set_channels_replaces_a_native_layout_with_another_count() {
		let mut frame = Audio::empty();
		frame.set_channel_layout(ChannelLayout::STEREO);
		frame.set_channels(1);
		assert!(frame.channel_layout().is_valid());
		assert_eq!(frame.channel_layout(), ChannelLayout::MONO);
	}

	#[test]
	fn set_channels_replaces_a_custom_layout_with_another_count() {
		let channels = [CustomChannel::from(Channel::FrontLeft), CustomChannel::from(Channel::FrontRight)];
		let mut frame = Audio::empty();
		frame.set_channel_layout(ChannelLayout::custom(&channels));
		frame.set_channels(3);
		let layout = frame.channel_layout();
		assert!(layout.is_valid());
		assert_eq!(layout.channels(), 3);
		assert_eq!(layout.custom_channels(), None);
	}
}
