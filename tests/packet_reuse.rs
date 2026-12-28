#![cfg(all(feature = "format", feature = "ffmpeg_5_0"))]

use std::sync::Arc;

use ffmpeg::{format, Packet};

// Four silent mono samples in an 8 kHz PCM WAV.
const WAV: &str = "data:audio/wav;base64,UklGRiwAAABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0YQgAAAAAAAAAAAAAAA==";

#[test]
fn interleaved_write_transfers_the_packet() {
	let mut input = format::input(WAV).unwrap();
	let wav = format::output::by_name("wav").next().unwrap();
	let mut output = format::io::output(std::io::sink(), wav).unwrap();
	output
		.add_stream()
		.unwrap()
		.set_parameters(input.stream(0).unwrap().parameters());
	output.write_header().unwrap();
	let mut packet = Packet::empty();
	packet.read(&mut input).unwrap();
	packet.set_opaque_ref(42u32).unwrap();
	let original = packet.try_clone().unwrap();
	packet.write_interleaved(&mut output).unwrap();
	assert!(packet.data().is_none());
	assert!(packet.opaque_ref::<u32>().is_none());
	assert_eq!(original.opaque_ref::<u32>(), Some(&42));
	output.write_trailer().unwrap();
}

#[test]
fn read_releases_previous_packet() {
	let mut input = format::input(WAV).unwrap();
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
			graph.get("in").unwrap().source().add(&mut frame).unwrap();
			assert!(frame.is_empty());
			// The sink must release a populated destination independently of add.
			frame = Audio::new(Sample::I16(Type::Packed), 128, ChannelLayout::MONO);
			frame.set_opaque_ref(marker.clone()).unwrap();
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

#[test]
fn growth_clears_old_payload_beyond_the_padding() {
	let mut packet = Packet::copy(&[0x55; 100]);
	packet.try_shrink(1).unwrap();
	// Shrinking clears only the padding. Growing within the original allocation
	// exposes bytes beyond it that would otherwise still contain 0x55.
	packet.try_grow(80).unwrap();
	let data = packet.data().unwrap();
	assert_eq!(data[0], 0x55);
	assert_eq!(&data[1..], &[0; 80]);
}

#[test]
fn bitstream_filter_releases_reused_output() {
	use ffmpeg::codec::{bitstream_filter::BitStreamFilter, Parameters};

	let mut filter = BitStreamFilter::new("null", &Parameters::new()).unwrap();
	let mut output = Packet::empty();
	let marker = Arc::new(());
	for i in 1..=5u8 {
		let mut input = Packet::copy(&[i]);
		input.set_opaque_ref(marker.clone()).unwrap();
		filter.send_packet(input).unwrap();
		filter.receive_packet(&mut output).unwrap();
		assert_eq!(output.data().unwrap(), &[i]);
		assert!(output.opaque_ref::<Arc<()>>().is_some());
		assert_eq!(Arc::strong_count(&marker), 2);
	}
	assert!(filter.receive_packet(&mut output).is_err());
	assert_eq!(Arc::strong_count(&marker), 1);
}

#[test]
fn empty_packet_stays_a_decoder_flush_packet() {
	use ffmpeg::{codec::Context, decoder};
	for grow in [false, true] {
		let mut packet = Packet::empty();
		if grow {
			packet.try_grow(0).unwrap();
		}
		else {
			packet.make_writable().unwrap();
		}
		assert!(packet.data().is_none());
		if let Some(codec) = decoder::find_by_name("h264") {
			let mut decoder = Context::for_codec(&codec).decoder().open_as(codec).unwrap();
			decoder.send_packet(&packet).unwrap();
		}
	}
}
