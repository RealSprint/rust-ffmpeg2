#![cfg(all(feature = "format", feature = "ffmpeg_5_1"))]

use ffmpeg::{
	format::{sample::Type, Pixel, Sample},
	frame::{Audio, Video},
	ChannelLayout,
};

const FORMAT: Sample = Sample::I16(Type::Packed);

fn audio(value: i16, samples: usize) -> Audio {
	let mut frame = Audio::new(FORMAT, samples, ChannelLayout::MONO);
	frame.set_rate(8000);
	frame.plane_mut::<i16>(0).fill(value);
	frame
}

fn video(value: u8) -> Video {
	let mut frame = Video::new(Pixel::RGB24, 32, 32);
	frame.data_mut(0).fill(value);
	frame
}

#[test]
fn copying_into_reused_frames_preserves_other_references() {
	let original = video(10);
	let mut dest = original.clone();
	dest.deep_clone(&video(200));
	assert_eq!(dest.data(0)[0], 200);
	assert_eq!(original.data(0)[0], 10);
	let original = audio(10, 128);
	let mut dest = original.clone();
	dest.clone_from(&audio(200, 128));
	assert_eq!(dest.plane::<i16>(0)[0], 200);
	assert_eq!(original.plane::<i16>(0)[0], 10);
}

#[cfg(feature = "filter")]
fn video_graph() -> ffmpeg::filter::Graph {
	use ffmpeg::filter;
	let mut graph = filter::Graph::new();
	let args = "video_size=32x32:pix_fmt=rgb24:time_base=1/25:pixel_aspect=1/1";
	graph.add(&filter::find("buffer").unwrap(), "in", args).unwrap();
	graph.add(&filter::find("buffersink").unwrap(), "out", "").unwrap();
	graph
		.output("in", 0)
		.unwrap()
		.input("out", 0)
		.unwrap()
		.parse("null")
		.unwrap();
	graph.validate().unwrap();
	graph
}

#[cfg(feature = "filter")]
#[test]
fn submission_transfers_the_picture_and_metadata() {
	let mut graph = video_graph();
	let mut input = video(42);
	input.set_opaque_ref(17u32).unwrap();
	let data = input.data(0).as_ptr();
	graph.get("in").unwrap().source().add(&mut input).unwrap();
	assert!(input.is_empty());
	assert!(input.opaque_ref::<u32>().is_none());
	graph.get("in").unwrap().source().flush().unwrap();
	let mut output = Video::empty();
	graph.get("out").unwrap().sink().frame(&mut output).unwrap();
	assert_eq!(output.data(0).as_ptr(), data);
	assert_eq!(output.opaque_ref::<u32>(), Some(&17));
	assert_eq!(output.data_mut(0).as_ptr(), data);
}

#[test]
fn clone_from_replaces_the_whole_picture_and_side_data() {
	use ffmpeg::frame::side_data::Type::SeiUnregistered;
	let mut source = video(200);
	source.set_opaque_ref(42u32).unwrap();
	source.new_side_data(SeiUnregistered, 16).unwrap();
	for mut dest in [Video::empty(), Video::new(Pixel::RGB24, 16, 16), video(10)] {
		dest.set_opaque_ref(1u32).unwrap();
		dest.new_side_data(SeiUnregistered, 17).unwrap();
		for _ in 0..3 {
			dest.clone_from(&source);
			assert_eq!((dest.width(), dest.height()), (32, 32));
			assert_eq!(dest.data(0)[0], 200);
			dest.data_mut(0)[0] = 100;
			assert_eq!(source.data(0)[0], 200);
			assert_eq!(dest.opaque_ref::<u32>(), Some(&42));
			assert_eq!(dest.side_data_iter().count(), 1);
			assert_eq!(dest.side_data(SeiUnregistered).unwrap().data().len(), 16);
		}
	}
}

#[test]
fn deep_clone_allocates_independent_pixels() {
	let mut source = video(200);
	source.set_opaque_ref(42u32).unwrap();
	let mut dest = Video::empty();
	dest.deep_clone(&source);
	assert_eq!(dest.width(), source.width());
	assert_eq!(dest.opaque_ref::<u32>(), Some(&42));
	assert_ne!(dest.data(0).as_ptr(), source.data(0).as_ptr());
	assert_eq!(dest.data(0)[0], 200);
}

#[test]
fn audio_clone_from_replaces_size_and_samples() {
	let source = audio(200, 128);
	let mut dest = audio(10, 64);
	dest.clone_from(&source);
	assert_eq!(dest.samples(), 128);
	assert_eq!(dest.plane::<i16>(0)[127], 200);
	dest.plane_mut::<i16>(0)[127] = 1;
	assert_eq!(source.plane::<i16>(0)[127], 200);
}

#[test]
fn empty_frames_can_be_cloned() {
	let mut source = Video::empty();
	source.set_pts(Some(42));
	let mut dest = video(10);
	assert!(source.clone().is_empty());
	dest.clone_from(&source);
	assert!(dest.is_empty());
	assert_eq!(dest.pts(), Some(42));
	dest.deep_clone(&source);
	assert!(dest.is_empty());
	let mut audio = Audio::empty();
	audio.set_channel_layout(ChannelLayout::STEREO);
	let copy = audio.clone();
	assert!(copy.is_empty());
	assert_eq!(copy.channel_layout(), ChannelLayout::STEREO);
}
