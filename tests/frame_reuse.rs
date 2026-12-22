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
fn video_mutable_views_detach_shared_buffers() {
	let original = video(10);
	original.clone().data_mut(0)[0] = 200;
	assert_eq!(original.data(0)[0], 10);
	original.clone().plane_mut::<[u8; 3]>(0)[0] = [200; 3];
	assert_eq!(original.data(0)[0], 10);
}

#[test]
fn audio_mutable_views_detach_shared_buffers() {
	let original = audio(10, 128);
	original.clone().data_mut(0)[0] = 200;
	assert_eq!(original.plane::<i16>(0)[0], 10);
	original.clone().plane_mut::<i16>(0)[0] = 200;
	assert_eq!(original.plane::<i16>(0)[0], 10);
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

#[cfg(feature = "resampling")]
#[test]
fn resampling_preserves_shared_output() {
	use ffmpeg::software::resampler;

	let spec = || (FORMAT, ChannelLayout::MONO, 8000);
	let mut resampler = resampler(spec(), spec()).unwrap();
	let mut output = Audio::empty();
	resampler.run(&audio(10, 128), &mut output).unwrap();
	let first = output.clone();
	resampler.run(&audio(200, 128), &mut output).unwrap();
	assert_eq!(output.plane::<i16>(0)[0], 200);
	assert_eq!(first.plane::<i16>(0)[0], 10);
}

#[cfg(feature = "resampling")]
#[test]
fn flushing_preserves_shared_output() {
	use ffmpeg::software::resampler;

	let spec = || (FORMAT, ChannelLayout::MONO, 8000);
	let mut resampler = resampler(spec(), spec()).unwrap();
	// Leave the second half buffered for flush.
	let mut input = audio(10, 128);
	input.plane_mut::<i16>(0)[64..].fill(200);
	let mut output = audio(0, 64);
	resampler.run(&input, &mut output).unwrap();
	let first = output.clone();
	resampler.flush(&mut output).unwrap();
	assert_eq!(output.plane::<i16>(0)[0], 200);
	assert_eq!(first.plane::<i16>(0)[0], 10);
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

#[cfg(all(feature = "filter", feature = "software-scaling"))]
#[test]
fn scaler_reuse_preserves_queued_pictures() {
	use ffmpeg::software::{scaler, scaling::Flags};

	let mut graph = video_graph();
	let mut scaler = scaler(Pixel::RGB24, Flags::BILINEAR, (32, 32), (32, 32)).unwrap();
	let mut scaled = Video::empty();
	for value in [10, 200] {
		scaler.run(&video(value), &mut scaled).unwrap();
		graph.get("in").unwrap().source().add(&scaled).unwrap();
	}
	let mut output = Video::empty();
	for value in [10, 200] {
		graph.get("out").unwrap().sink().frame(&mut output).unwrap();
		assert_eq!(output.data(0)[0], value);
	}
}

#[cfg(feature = "filter")]
#[test]
fn owned_submission_transfers_the_picture_and_metadata() {
	let mut graph = video_graph();
	let mut input = video(42);
	input.set_opaque_ref(17u32).unwrap();
	let data = input.data(0).as_ptr();
	graph.get("in").unwrap().source().add_owned(input).unwrap();
	let mut output = Video::empty();
	graph.get("out").unwrap().sink().frame(&mut output).unwrap();
	assert_eq!(output.data(0).as_ptr(), data);
	assert_eq!(output.opaque_ref::<u32>(), Some(&17));
	assert_eq!(output.data_mut(0).as_ptr(), data);
}
