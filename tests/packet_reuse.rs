#![cfg(all(feature = "format", feature = "ffmpeg_5_0"))]

use std::sync::Arc;

use ffmpeg::{format, Packet};

#[test]
fn read_releases_previous_packet() {
	// Four silent mono samples in an 8 kHz PCM WAV.
	let mut input =
		format::input("data:audio/wav;base64,UklGRiwAAABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0YQgAAAAAAAAAAAAAAA==")
			.unwrap();
	let mut packet = Packet::copy(b"old");
	let marker = Arc::new(());
	packet.set_opaque_ref(marker.clone()).unwrap();
	packet.read(&mut input).unwrap();
	assert_eq!(packet.data().unwrap(), &[0; 8]);
	assert_eq!(Arc::strong_count(&marker), 1);

	packet.set_opaque_ref(marker.clone()).unwrap();
	assert!(matches!(packet.read(&mut input), Err(ffmpeg::Error::Eof)));
	assert_eq!(Arc::strong_count(&marker), 1);
}

#[cfg(feature = "filter")]
mod sink {
	use ffmpeg::{
		filter,
		format::{sample::Type, Sample},
		frame::Audio,
		ChannelLayout,
	};

	use super::*;

	fn reuse_frame(samples: bool) {
		let mut graph = filter::Graph::new();
		let args = "time_base=1/8000:sample_rate=8000:sample_fmt=s16:channel_layout=mono";
		graph.add(&filter::find("abuffer").unwrap(), "in", args).unwrap();
		graph.add(&filter::find("abuffersink").unwrap(), "out", "").unwrap();
		graph
			.output("in", 0)
			.unwrap()
			.input("out", 0)
			.unwrap()
			.parse("anull")
			.unwrap();
		graph.validate().unwrap();

		let marker = Arc::new(());
		{
			let mut frame = Audio::new(Sample::I16(Type::Packed), 128, ChannelLayout::MONO);
			frame.set_rate(8000);
			frame.data_mut(0).fill(0);
			frame.set_opaque_ref(marker.clone()).unwrap();
			graph.get("in").unwrap().source().add(&frame).unwrap();
			assert!(frame.opaque_ref::<Arc<()>>().is_some());
			let mut output = graph.get("out").unwrap();
			let mut sink = output.sink();
			if samples {
				sink.samples(&mut frame, 128).unwrap();
			}
			else {
				sink.frame(&mut frame).unwrap();
			}
			assert_eq!(frame.samples(), 128);
			assert!(frame.opaque_ref::<Arc<()>>().is_some());
		}
		drop(graph);
		assert_eq!(Arc::strong_count(&marker), 1);
	}

	#[test]
	fn frame_releases_previous_output() {
		reuse_frame(false);
	}

	#[test]
	fn samples_releases_previous_output() {
		reuse_frame(true);
	}
}

#[test]
fn grow_detaches_even_when_reallocation_keeps_the_same_size() {
	let mut original = Packet::copy(&[9; 8]);
	original.shrink(1);
	let mut copy = original.clone();
	// With FFmpeg's padding and allocation slack the requested capacity is
	// exactly the existing capacity. Check before data_mut can detach it.
	copy.try_grow(3).unwrap();
	assert_ne!(original.data().unwrap().as_ptr(), copy.data().unwrap().as_ptr());
	assert_eq!(copy.data().unwrap(), &[9, 0, 0, 0]);
}

#[test]
fn shrinking_a_clone_does_not_zero_the_original() {
	let original = Packet::copy(&[9; 8]);
	let mut copy = original.clone();
	copy.shrink(2);
	assert_eq!(copy.data().unwrap(), &[9; 2]);
	assert_eq!(original.data().unwrap(), &[9; 8]);
}

#[test]
fn mutable_access_detaches_a_clone() {
	assert!(Packet::empty().data_mut().is_none());
	let original = Packet::copy(b"abc");
	let mut copy = original.clone();
	copy.data_mut().unwrap()[0] = b'x';
	assert_eq!(original.data().unwrap(), b"abc");
	assert_eq!(copy.data().unwrap(), b"xbc");
}

#[test]
fn try_shrink_preserves_properties_and_skips_non_shrinking_sizes() {
	let mut original = Packet::copy(b"abc");
	original.set_pts(Some(42));
	original.set_opaque_ref(17u32).unwrap();
	let mut copy = original.try_clone().unwrap();
	for size in [3, usize::MAX] {
		copy.try_shrink(size).unwrap();
		assert_eq!(copy.data().unwrap().as_ptr(), original.data().unwrap().as_ptr());
		assert_eq!(copy.size(), 3);
	}
	copy.try_shrink(0).unwrap();
	assert_eq!(copy.size(), 0);
	assert_eq!(copy.pts(), Some(42));
	assert_eq!(copy.opaque_ref::<u32>(), Some(&17));
	assert_eq!(original.data().unwrap(), b"abc");
}
