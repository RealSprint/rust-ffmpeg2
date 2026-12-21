#![cfg(all(feature = "format", feature = "ffmpeg_6_0"))]

use ffmpeg::{
	codec::{Capabilities, Context, Flags},
	decoder, encoder,
	format::Pixel,
	frame::{side_data::Type, Video},
	Dictionary, Frame, Packet,
};

#[test]
fn edits_detach_shared_payload_and_preserve_metadata() {
	let mut original = Packet::copy(b"abc");
	original.set_opaque_ref(17u32).unwrap();
	for extra in [0, 3] {
		let mut packet = original.clone();
		if extra == 0 {
			packet.make_writable().unwrap();
		}
		else {
			packet.try_grow(extra).unwrap();
			assert_eq!(packet.data().unwrap(), b"abc\0\0\0");
		}
		packet.data_mut().unwrap()[0] = 1;
		assert_eq!(original.data().unwrap(), b"abc");
		assert_eq!(packet.opaque_ref::<u32>(), Some(&17));
	}
	for extra in [usize::MAX, i32::MAX as usize] {
		assert!(original.try_grow(extra).is_err());
		assert_eq!(original.data().unwrap(), b"abc");
	}
	let mut empty = Packet::empty();
	empty.set_opaque_ref(42u32).unwrap();
	empty.try_grow(0).unwrap();
	empty.grow(1);
	assert_eq!(empty.data().unwrap(), &[0]);
	assert_eq!(empty.opaque_ref::<u32>(), Some(&42));
}

#[test]
fn repeated_sei_payloads_borrow_the_frame() {
	let mut frame = Frame::empty();
	assert_eq!(frame.side_data_iter().count(), 0);
	for (kind, byte) in [(Type::SeiUnregistered, 1), (Type::A53CC, 2), (Type::SeiUnregistered, 3)] {
		let mut side = frame.new_side_data(kind, 16).unwrap();
		assert_eq!(side.data(), &[0; 16]);
		unsafe { (*side.as_mut_ptr()).data.write_bytes(byte, 16) };
	}
	let payloads: Vec<&[u8]> = frame
		.side_data_iter()
		.filter(|side| side.kind() == Type::SeiUnregistered)
		.map(|side| side.data())
		.collect();
	assert_eq!(payloads, [&[1; 16][..], &[3; 16][..]]);
	frame.remove_side_data(Type::SeiUnregistered);
	assert_eq!(frame.side_data_iter().next().unwrap().kind(), Type::A53CC);
	assert!(frame.side_data(Type::SeiUnregistered).is_none());
	assert!(frame.new_side_data(Type::SeiUnregistered, 0).unwrap().data().is_empty());
}

#[test]
fn extradata_excludes_padding_and_handles_missing_data() {
	let mut ctx = Context::new();
	assert!(ctx.extradata().is_empty());
	unsafe {
		let raw = ctx.as_mut_ptr();
		(*raw).extradata_size = 2;
		assert!(ctx.extradata().is_empty());
		(*raw).extradata = ffmpeg::ffi::av_mallocz(2 + ffmpeg::ffi::AV_INPUT_BUFFER_PADDING_SIZE as usize).cast();
		assert!(!(*raw).extradata.is_null());
		(*raw).extradata.write(7);
		assert_eq!(ctx.extradata(), &[7, 0]);
		(*raw).extradata_size = -1;
		assert!(ctx.extradata().is_empty());
		(*raw).extradata_size = 2;
	}
}

// Exercise opaque_ref through both codecs with actual B-frame
// reordering.
#[test]
fn copy_opaque_tracks_reordered_pictures() {
	let (Some(codec), Some(h264)) = (encoder::find_by_name("libx264"), decoder::find_by_name("h264"))
	else {
		return; // Optional codecs in FFmpeg builds.
	};
	assert!(codec.capabilities().contains(Capabilities::ENCODER_REORDERED_OPAQUE));
	let mut enc = Context::for_codec(&codec).encoder().video().unwrap();
	enc.set_width(64);
	enc.set_height(64);
	enc.set_format(Pixel::YUV420P);
	enc.set_time_base(Some((1, 25)));
	enc.set_max_b_frames(2);
	enc.add_flags(Flags::COPY_OPAQUE);
	let mut opts = Dictionary::new();
	opts.set("x264-params", "b-adapt=0:scenecut=0:rc-lookahead=12");
	let mut enc = enc.open_with(opts).unwrap();
	let mut dec = Context::for_codec(&h264).decoder();
	dec.add_flags(Flags::COPY_OPAQUE);
	let mut dec = dec.open_as(h264).unwrap();

	for pts in 0..8i64 {
		let mut frame = Video::new(Pixel::YUV420P, 64, 64);
		for plane in 0..frame.planes() {
			frame.data_mut(plane).fill(128);
		}
		frame.set_pts(Some(pts));
		frame.set_opaque_ref(pts).unwrap();
		enc.send_frame(&frame.try_clone().unwrap()).unwrap();
	}
	enc.send_eof().unwrap();
	let mut coded = Vec::new();
	let mut decoded = Vec::new();
	let mut packet = Packet::empty();
	let mut frame = Frame::empty();
	let mut drain = |dec: &mut decoder::Opened| {
		while dec.receive_frame(&mut frame).is_ok() {
			let record = frame.take_opaque_ref::<i64>().unwrap();
			assert_eq!(Some(*record), frame.pts());
			decoded.push(*record);
		}
	};
	while enc.receive_packet(&mut packet).is_ok() {
		let record = *packet.opaque_ref::<i64>().unwrap();
		assert_eq!(Some(record), packet.pts());
		coded.push(record);
		dec.send_packet(&packet).unwrap();
		drain(&mut dec);
	}
	dec.send_eof().unwrap();
	drain(&mut dec);
	assert!(coded.windows(2).any(|pair| pair[0] > pair[1]));
	assert_eq!(decoded, (0..8).collect::<Vec<_>>());
}
