//! Opt-in GPU conversion for compositors that cannot apply the advertised BT.709 matrix.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_video::{VideoColorMatrix, VideoColorRange, VideoColorimetry};

use crate::wayland::Display;

/// Whether the colors of BT.709 video come out right, which is what most video in HD uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSupport {
    /// The compositor says that it understands them.
    Native,
    /// It doesn't, so they can be wrong. [`VideoBuilder::rgb_for_bt709`](crate::VideoBuilder::rgb_for_bt709)
    /// can correct them.
    Convertible,
    /// It doesn't, and nothing here can convert them on the GPU into something that it takes.
    Unsupported,
}

/// The connection of the app's windows. It isn't kept open for this.
static DISPLAY: Mutex<Weak<Display>> = Mutex::new(Weak::new());

pub(crate) fn remember(display: &Arc<Display>) {
    *DISPLAY.lock().unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(display);
}

/// Finds out what the compositor and the GPU can do with the colors of BT.709 video.
///
/// `None` before the first window is open, and if it isn't on Wayland. The first call can take a moment,
/// because it may load GStreamer's plugins, so don't make it where the app draws or handles messages.
pub fn color_support() -> Option<ColorSupport> {
    let display = DISPLAY.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
    let find_out = || {
        if display.knows_bt709 {
            return ColorSupport::Native;
        }
        let sink = gst::init().ok().and_then(|()| display.sink().ok());
        match sink.and_then(|sink| rgb_sink(&sink, false)) {
            Some(_) => ColorSupport::Convertible,
            None => ColorSupport::Unsupported,
        }
    };
    Some(*display.color_support.get_or_init(find_out))
}

/// Lets the sink tell a compositor that knows BT.709 when a video uses it. With missing tags, the sink would
/// say nothing, and the compositor could take it for BT.601.
pub(crate) fn tell(sink: &gst::Element, guess: bool) {
    if let Some(pad) = sink.static_pad("sink") {
        complete_tags(&pad, guess);
    }
}

/// Keeps the real Wayland sink available to the player for positioning and frame events.
///
/// With `guess`, untagged video in HD counts as BT.709.
pub(crate) fn rgb_sink(sink: &gst::Element, guess: bool) -> Option<gst::Element> {
    let processor = gst::ElementFactory::make("vapostproc").build().ok()?;
    let source = processor.static_pad("src")?.query_caps(None);
    let destination = sink.static_pad("sink")?.query_caps(None);
    let rgb = formats(&source.intersect(&destination), &["AR24", "XR24", "AB24", "XB24"]);
    let input = nv12_input(&processor.static_pad("sink")?.query_caps(None), &destination);
    if rgb.is_empty() || input.is_empty() {
        return None;
    }

    let output = dma_caps(rgb).build();
    let filter = gst::ElementFactory::make("capsfilter").property("caps", output).build().ok()?;
    complete_tags(&processor.static_pad("sink")?, guess);
    let convert = gst::Bin::new();
    convert.add_many([&processor, &filter]).ok()?;
    processor.link(&filter).ok()?;
    for (element, name) in [(&processor, "sink"), (&filter, "src")] {
        convert.add_pad(&gst::GhostPad::with_target(&element.static_pad(name)?).ok()?).ok()?;
    }

    let switch = rgb_switch(&convert, input, &destination, guess)?;
    let bin = gst::Bin::new();
    bin.add_many([&switch, sink]).ok()?;
    switch.link(sink).ok()?;
    bin.add_pad(&gst::GhostPad::with_target(&switch.static_pad("sink")?).ok()?).ok()?;
    Some(bin.upcast())
}

fn rgb_switch(
    convert: &impl IsA<gst::Element>,
    input: gst::Caps,
    destination: &gst::CapsRef,
    guess: bool,
) -> Option<gst::Element> {
    let switch = gst::ElementFactory::make("switchbin").property("num-paths", 2u32).build().ok()?;
    let paths = switch.dynamic_cast_ref::<gst::ChildProxy>()?;
    // switchbin answers ACCEPT_CAPS from its paths without asking the downstream sink.
    paths.child_by_name("path1")?.set_property("caps", destination.to_owned());
    let path = paths.child_by_name("path0")?;
    path.set_property("caps", &input);
    path.set_property("element", convert.as_ref());
    let convert = convert.as_ref().clone();
    switch.static_pad("sink")?.add_probe(
        gst::PadProbeType::EVENT_DOWNSTREAM,
        move |pad, info| {
            if let Some(event) = info.event()
                && let gst::EventView::Caps(event) = event.view()
                && let Some(switch) = pad.parent_element()
                && let Some(proxy) = switch.dynamic_cast_ref::<gst::ChildProxy>()
                && let Some(path) = proxy.child_by_name("path0")
            {
                let caps = event.caps();
                // An intersection can match even when the incoming caps omit dimensions, for example. In
                // that case switchbin selects path 0, so leave that path empty to pass the caps through.
                let converts = caps.is_subset(&input) && bt709_caps(caps, guess).is_some();
                let element = converts.then_some(&convert);
                if path.property::<Option<gst::Element>>("element").as_ref() != element {
                    path.set_property("element", element);
                }
            }
            gst::PadProbeReturn::Ok
        },
    )?;
    Some(switch)
}

/// Changes the caps that arrive at a pad to those of [`bt709_caps`], because neither the processor nor the
/// sink knows what to do with missing tags.
fn complete_tags(pad: &gst::Pad, guess: bool) {
    pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
        if let Some(gst::PadProbeData::Event(event)) = &mut info.data
            && let gst::EventView::Caps(caps) = event.view()
            && let Some(caps) = bt709_caps(caps.caps(), guess)
        {
            *event = gst::event::Caps::builder(&caps).seqnum(event.seqnum()).build();
        }
        gst::PadProbeReturn::Ok
    });
}

/// The caps of a video with the matrix of BT.709, with everything that its tags leave out. `None` for all
/// other videos.
///
/// Most videos of the sites have no tags, and many have only the matrix. Without any, `guess` decides
/// by the size, with the same limits as mpv. Smaller ones count as BT.601, which niri takes them for too.
fn bt709_caps(caps: &gst::CapsRef, guess: bool) -> Option<gst::Caps> {
    let structure = caps.structure(0)?;
    let full = match structure.get::<&str>("colorimetry") {
        Ok(tags) => {
            let tags: VideoColorimetry = tags.parse().ok()?;
            if tags.matrix() != VideoColorMatrix::Bt709 {
                return None;
            }
            tags.range() == VideoColorRange::Range0_255
        }
        Err(_) if !guess => return None,
        Err(_) => {
            let size = |name| structure.get::<i32>(name).ok();
            if size("width")? < 1280 && size("height")? <= 576 {
                return None;
            }
            false
        }
    };
    // Range, matrix, transfer and primaries, as numbers.
    let colorimetry = if full { "1:3:5:1" } else { "bt709" };
    let mut caps = caps.to_owned();
    caps.make_mut().set("colorimetry", colorimetry);
    Some(caps)
}

fn nv12_input(processor: &gst::CapsRef, destination: &gst::CapsRef) -> gst::Caps {
    // Decoders can choose a DMA-BUF modifier before providing colorimetry. Any advertised
    // input must also work as passthrough if the negotiated caps do not qualify for conversion.
    let shared = processor.intersect(destination);
    let nv12 = formats(&shared, &["NV12"]);
    if nv12.is_empty() {
        return gst::Caps::new_empty();
    }
    shared.intersect(&dma_caps(nv12).build())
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
        selects_for_conversion(false);
        selects_for_conversion(true);
    }

    fn selects_for_conversion(guess: bool) {
        gst::init().unwrap();
        let output = gst::ElementFactory::make("fakesink").build().unwrap();
        let sink = output.static_pad("sink").unwrap();
        let convert = gst::ElementFactory::make("identity").build().unwrap();
        let processor = "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=NV12,\
                         width=(int)[1,1920],height=(int)[1,1080]"
            .parse::<gst::Caps>()
            .unwrap();
        let destination =
            "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=(string){NV12,P010};\
                           video/x-raw,format=NV12"
                .parse::<gst::Caps>()
                .unwrap();
        let input = nv12_input(&processor, &destination);
        let switch = rgb_switch(&convert, input, &destination, guess).unwrap();
        let path =
            switch.dynamic_cast_ref::<gst::ChildProxy>().unwrap().child_by_name("path0").unwrap();
        let input = switch.static_pad("sink").unwrap();
        switch.static_pad("src").unwrap().link(&sink).unwrap();
        sink.set_active(true).unwrap();
        switch.set_state(gst::State::Ready).unwrap();
        input.set_active(true).unwrap();
        let check = |caps: &str, expected_conversion| {
            let caps = caps.parse::<gst::Caps>().unwrap();
            assert!(input.send_event(gst::event::Caps::new(&caps)));
            let using_converter = switch.property::<u32>("current-path") == 0
                && path.property::<Option<gst::Element>>("element").is_some();
            assert_eq!(using_converter, expected_conversion, "{caps}");
        };
        let nv12 = "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=NV12";
        let bt709 = format!("{nv12},width=1920,height=1080,colorimetry=bt709");
        check(&bt709, true);
        // A size that is only partly known could be too large.
        check(&format!("{nv12},width=1920,colorimetry=bt709"), false);
        check(&bt709, true);
        check(&format!("{nv12},width=1921,height=1080,colorimetry=bt709"), false);
        check(&format!("{nv12},width=1920,height=1081,colorimetry=bt709"), false);
        check(&format!("{nv12},width=1920,height=1080,colorimetry=bt601"), false);
        check(
            "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=P010,colorimetry=bt2100-pq",
            false,
        );
        // Without tags, only the size can tell.
        check(&format!("{nv12},width=1280,height=720"), guess);
        check(&format!("{nv12},width=854,height=480"), false);
        // An upright short.
        check(&format!("{nv12},width=480,height=854"), guess);
        // Only the matrix, as many H.264 and AV1 videos of the sites have it.
        check(&format!("{nv12},width=854,height=480,colorimetry=(string)0:3:0:0"), true);
        check(&format!("{nv12},width=854,height=480,colorimetry=(string)2:3:0:0"), true);
        check(&format!("{nv12},width=1920,height=1080,colorimetry=(string)0:4:0:0"), false);
        check("video/x-raw,format=NV12,colorimetry=bt709", false);
        input.set_active(false).unwrap();
        switch.set_state(gst::State::Null).unwrap();
        sink.set_active(false).unwrap();
    }

    #[test]
    fn completes_the_tags() {
        gst::init().unwrap();
        let complete = |tags: &str, guess| {
            let sink = gst::ElementFactory::make("fakesink").build().unwrap();
            tell(&sink, guess);
            let pad = sink.static_pad("sink").unwrap();
            pad.set_active(true).unwrap();
            let caps = format!("video/x-raw,format=NV12,{tags}").parse::<gst::Caps>().unwrap();
            pad.send_event(gst::event::StreamStart::new("test"));
            assert!(pad.send_event(gst::event::Caps::new(&caps)));
            let caps = pad.current_caps().unwrap();
            caps.structure(0).unwrap().get::<String>("colorimetry").ok()
        };
        assert_eq!(complete("width=1920,height=1080", true).as_deref(), Some("bt709"));
        assert_eq!(complete("width=1920,height=1080", false), None);
        assert_eq!(complete("width=640,height=480", true), None);
        for (tags, completed) in [
            ("bt709", "bt709"),
            ("0:3:0:0", "bt709"),
            ("1:3:5:1", "1:3:5:1"),
            ("bt601", "bt601"),
            ("bt2100-pq", "bt2100-pq"),
        ] {
            let caps = format!("width=640,height=480,colorimetry=(string){tags}");
            assert_eq!(complete(&caps, false).as_deref(), Some(completed), "{tags}");
        }
    }

    #[test]
    fn advertises_only_nv12_modifiers_the_sink_can_import() {
        gst::init().unwrap();
        let caps = |formats| dma_caps(formats).build();
        let destination = caps(vec!["NV12:0x02".into(), "AR24:0x03".into()]);
        let rgb = caps(vec!["AR24:0x03".into()]);
        assert_eq!(formats(&rgb.intersect(&destination), &["AR24"]), ["AR24:0x03"]);

        let output =
            gst::ElementFactory::make("capsfilter").property("caps", &destination).build().unwrap();
        let convert = gst::ElementFactory::make("identity").build().unwrap();
        let incompatible = caps(vec!["NV12:0x01".into()]);
        assert!(nv12_input(&incompatible, &destination).is_empty());
        let processor = caps(vec!["NV12:0x01".into(), "NV12:0x02".into()]);
        let input = nv12_input(&processor, &destination);
        let switch = rgb_switch(&convert, input, &destination, false).unwrap();
        switch.link(&output).unwrap();

        let bt601 = |modifier| {
            format!(
                "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=NV12:{modifier},\
                 width=1280,height=720,colorimetry=bt601"
            )
            .parse::<gst::Caps>()
            .unwrap()
        };
        // The decoder can query formats before producing caps with a colorimetry field.
        let upstream = switch.static_pad("sink").unwrap();
        let advertised = upstream.query_caps(None);
        assert!(advertised.is_subset(&destination), "{advertised}");
        assert!(advertised.can_intersect(&bt601("0x02")));
        assert!(upstream.query_accept_caps(&bt601("0x02")));
        assert!(!upstream.query_accept_caps(&bt601("0x01")));
    }
}
