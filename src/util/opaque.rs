//! Immutable Rust metadata carried by FFmpeg's opaque_ref, independent of
//! opaque. Raw FFI users must preserve the buffer and its data pointer (use
//! av_buffer_ref to share it) and must never reuse our private owner marker for
//! another buffer.

use std::{any::Any, ffi::c_void, sync::Arc};

use crate::{ffi::*, Error, Frame};
#[cfg(all(feature = "codec", feature = "ffmpeg_5_0"))]
use crate::{
	packet::{Mut, Ref},
	Packet,
};

type Metadata = Arc<dyn Any + Send + Sync>;

// A non-zero-sized static has a unique address. Check it before touching data,
// which for a foreign buffer may not even be accessible to the CPU.
static OWNER: u8 = 0;

unsafe extern "C" fn free(_: *mut c_void, data: *mut u8) {
	// FFmpeg calls this exactly once, on whichever thread drops the last ref.
	// An unwinding destructor must not cross the C boundary.
	if let Err(payload) = std::panic::catch_unwind(|| unsafe { drop(Box::from_raw(data.cast::<Metadata>())) }) {
		// Even the panic payload may have a panicking destructor.
		std::mem::forget(payload);
	}
}

unsafe fn create(data: *mut u8) -> *mut AVBufferRef {
	// No bytes are exposed to FFmpeg. Only free and metadata interpret data.
	unsafe {
		av_buffer_create(
			data,
			0,
			Some(free),
			std::ptr::addr_of!(OWNER).cast_mut().cast(),
			AV_BUFFER_FLAG_READONLY,
		)
	}
}

fn attach(
	slot: &mut *mut AVBufferRef,
	value: Metadata,
	allocate: unsafe fn(*mut u8) -> *mut AVBufferRef,
) -> Result<(), Error> {
	if !slot.is_null() {
		return Err(Error::from(-libc::EEXIST));
	}
	let data = Box::into_raw(Box::new(value));
	let buffer = unsafe { allocate(data.cast()) };
	if buffer.is_null() {
		// av_buffer_create leaves ownership with the caller on failure.
		unsafe { drop(Box::from_raw(data)) };
		return Err(Error::from(-libc::ENOMEM));
	}
	*slot = buffer;
	Ok(())
}

// The caller must borrow a live reference from its packet/frame for the
// result's lifetime.
unsafe fn metadata(buffer: &AVBufferRef) -> Option<&Metadata> {
	if av_buffer_get_opaque(buffer) != std::ptr::addr_of!(OWNER).cast_mut().cast() {
		return None;
	}
	buffer.data.cast::<Metadata>().as_ref()
}

macro_rules! opaque_ref {
	($owner:ty) => {
		impl $owner {
			/// Attach immutable metadata without replacing any existing opaque_ref.
			/// Returns EEXIST for an occupied slot and ENOMEM on FFmpeg allocation
			/// failure. The value is dropped on error. Its destructor may run on
			/// any thread and should not panic.
			///
			/// FFmpeg shares this reference when copying properties. Raw FFI
			/// users must preserve its data pointer and private owner marker.
			pub fn set_opaque_ref<T: Any + Send + Sync>(&mut self, value: T) -> Result<(), Error> {
				// Exclusive access keeps the slot stable until ownership transfers.
				attach(unsafe { &mut (*self.as_mut_ptr()).opaque_ref }, Arc::new(value), create)
			}

			/// Borrow metadata of exactly this type. Foreign and empty slots return None.
			pub fn opaque_ref<T: Any + Send + Sync>(&self) -> Option<&T> {
				// The owner keeps this AVBufferRef alive throughout the borrow.
				unsafe { metadata((*self.as_ptr()).opaque_ref.as_ref()?)?.downcast_ref() }
			}

			/// Release this owner's reference and retain a shared value for use
			/// while editing the owner. Drop the result to simply release it.
			/// Foreign buffers and different types are left untouched.
			pub fn take_opaque_ref<T: Any + Send + Sync>(&mut self) -> Option<Arc<T>> {
				unsafe {
					let slot = &mut (*self.as_mut_ptr()).opaque_ref;
					// Acquire an independent strong reference before unref can free the box.
					let value = metadata(slot.as_ref()?)?.clone().downcast::<T>().ok()?;
					av_buffer_unref(slot);
					Some(value)
				}
			}
		}
	};
}

opaque_ref!(Frame);
#[cfg(all(feature = "codec", feature = "ffmpeg_5_0"))]
opaque_ref!(Packet);

#[cfg(test)]
mod tests {
	use std::sync::atomic::{AtomicUsize, Ordering};

	use super::*;

	struct Count(Arc<AtomicUsize>);
	impl Drop for Count {
		fn drop(&mut self) {
			self.0.fetch_add(1, Ordering::SeqCst);
		}
	}

	#[test]
	fn failed_allocation_reclaims_value() {
		let drops = Arc::new(AtomicUsize::new(0));
		let mut slot = std::ptr::null_mut();
		let result = attach(&mut slot, Arc::new(Count(drops.clone())), |_| std::ptr::null_mut());
		assert_eq!(result.unwrap_err().as_raw_error(), libc::ENOMEM);
		assert!(slot.is_null());
		assert_eq!(drops.load(Ordering::SeqCst), 1);
	}

	#[test]
	fn foreign_buffer_is_never_read_or_replaced() {
		let mut frame = Frame::empty();
		unsafe {
			let foreign = av_buffer_alloc(1);
			assert!(!foreign.is_null());
			(*frame.as_mut_ptr()).opaque_ref = foreign;
			assert!(frame.opaque_ref::<String>().is_none());
			assert!(frame.take_opaque_ref::<String>().is_none());
			assert!(frame.set_opaque_ref(42).is_err());
			assert_eq!((*frame.as_ptr()).opaque_ref, foreign);
		}
	}

	#[cfg(all(feature = "codec", feature = "ffmpeg_5_0"))]
	#[test]
	fn packet_references_release_once_across_threads() {
		let drops = Arc::new(AtomicUsize::new(0));
		let mut packet = Packet::copy(b"abc");
		packet.set_opaque_ref(Count(drops.clone())).unwrap();
		assert!(packet.set_opaque_ref(Count(drops.clone())).is_err());
		assert!(packet.take_opaque_ref::<String>().is_none());
		let mut copy = packet.try_clone().unwrap();
		let value = packet.take_opaque_ref::<Count>().unwrap();
		assert!(packet.opaque_ref::<Count>().is_none());
		assert!(std::ptr::eq(&*value, copy.opaque_ref::<Count>().unwrap()));
		drop(value);
		assert_eq!(drops.load(Ordering::SeqCst), 1);
		std::thread::spawn(move || copy.clone_from(&packet)).join().unwrap();
		assert_eq!(drops.load(Ordering::SeqCst), 2);
	}
}
