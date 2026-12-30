//! Opt-in GPU conversion for compositors that cannot apply the advertised BT.709 matrix.

use gstreamer as gst;
use gstreamer::prelude::*;

/// Keeps the real Wayland sink available to the player for positioning and frame events.
pub(crate) fn rgb_sink(sink: &gst::Element) -> Option<gst::Element> {
    let processor = gst::ElementFactory::make("vapostproc").build().ok()?;
    let source = processor.static_pad("src")?.query_caps(None);
    let destination = sink.static_pad("sink")?.query_caps(None);
    let rgb = formats(&source.intersect(&destination), &["AR24", "XR24", "AB24", "XB24"]);
    let nv12 = formats(&processor.static_pad("sink")?.query_caps(None), &["NV12"]);
    if rgb.is_empty() || nv12.is_empty() {
        return None;
    }

    let input = dma_caps(nv12).field("colorimetry", "bt709").build();
    let output = dma_caps(rgb).build();
    let filter = gst::ElementFactory::make("capsfilter").property("caps", output).build().ok()?;
    let convert = gst::Bin::new();
    convert.add_many([&processor, &filter]).ok()?;
    processor.link(&filter).ok()?;
    for (element, name) in [(&processor, "sink"), (&filter, "src")] {
        convert.add_pad(&gst::GhostPad::with_target(&element.static_pad(name)?).ok()?).ok()?;
    }

    let switch = rgb_switch(&convert, input)?;
    let bin = gst::Bin::new();
    bin.add_many([&switch, sink]).ok()?;
    switch.link(sink).ok()?;
    bin.add_pad(&gst::GhostPad::with_target(&switch.static_pad("sink")?).ok()?).ok()?;
    Some(bin.upcast())
}

fn rgb_switch(convert: &impl IsA<gst::Element>, input: gst::Caps) -> Option<gst::Element> {
    // Path 1 is the passthrough for other matrices, HDR, and system memory.
    let switch = gst::ElementFactory::make("switchbin").property("num-paths", 2u32).build().ok()?;
    let path = switch.dynamic_cast_ref::<gst::ChildProxy>()?.child_by_name("path0")?;
    path.set_property("caps", input);
    path.set_property("element", convert.as_ref());
    Some(switch)
}

fn dma_caps(formats: Vec<String>) -> gst::caps::Builder<gst::caps::HasFeatures> {
    gst::Caps::builder("video/x-raw")
        .features(["memory:DMABuf"])
        .field("format", "DMA_DRM")
        .field("drm-format", gst::List::new(formats))
}

/// A format and its modifier have to agree at both ends. A bare fourcc means linear memory.
fn formats(caps: &gst::CapsRef, fourccs: &[&str]) -> Vec<String> {
    let mut formats = Vec::new();
    let mut add = |format: &str| {
        let (fourcc, _) = format.split_once(':').unwrap_or((format, ""));
        if fourccs.contains(&fourcc) {
            formats.push(format.to_owned());
        }
    };
    for (structure, features) in caps.iter_with_features() {
        if !features.contains("memory:DMABuf") {
            continue;
        }
        if let Ok(format) = structure.get::<&str>("drm-format") {
            add(format);
        } else if let Ok(list) = structure.get::<gst::ListRef>("drm-format") {
            for format in list.as_slice().iter().filter_map(|value| value.get::<&str>().ok()) {
                add(format);
            }
        }
    }
    formats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_output_needs_a_shared_modifier() {
        gst::init().unwrap();
        let caps = |formats| {
            format!("video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=(string){formats}")
                .parse::<gst::Caps>()
                .unwrap()
        };
        let converter = caps("{NV12,AR24:0x01,XR24:0x02}");
        let compositor = caps("{NV12,AR24,XR24:0x02}");
        assert_eq!(formats(&converter.intersect(&compositor), &["AR24", "XR24"]), ["XR24:0x02"]);
        assert!(formats(&converter.intersect(&caps("{NV12,AR24}")), &["AR24"]).is_empty());
    }

    #[test]
    fn selects_only_bt709_nv12_dmabuf_for_conversion() {
        gst::init().unwrap();
        let output = gst::ElementFactory::make("fakesink").build().unwrap();
        let sink = output.static_pad("sink").unwrap();
        let convert = gst::ElementFactory::make("identity").build().unwrap();
        let input = dma_caps(vec!["NV12".into()]).field("colorimetry", "bt709").build();
        let switch = rgb_switch(&convert, input).unwrap();
        let input = switch.static_pad("sink").unwrap();
        switch.static_pad("src").unwrap().link(&sink).unwrap();
        sink.set_active(true).unwrap();
        switch.set_state(gst::State::Ready).unwrap();
        input.set_active(true).unwrap();
        let check = |caps: &str, path| {
            let caps = caps.parse::<gst::Caps>().unwrap();
            assert!(input.send_event(gst::event::Caps::new(&caps)));
            assert_eq!(switch.property::<u32>("current-path"), path);
        };
        check("video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=NV12,colorimetry=bt709", 0);
        check("video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=NV12,colorimetry=bt601", 1);
        check("video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=P010,colorimetry=bt2100-pq", 1);
        check("video/x-raw,format=NV12,colorimetry=bt709", 1);
        input.set_active(false).unwrap();
        switch.set_state(gst::State::Null).unwrap();
        sink.set_active(false).unwrap();
    }
}
