//! Makes one ordinary MP4 file out of the parts of an HLS stream, without encoding anything again.

use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use broadcast_core::Profile;
use broadcast_core::ids::TrackId;
use broadcast_core::stage::{Instant, Stage};
use isobmff::Limits;
use isobmff::plan::OwnedPlan;
use isobmff::writer::{Interleave, Layout, MovieHeader, Sink};
use transmux::mp4_demux::{Mp4Demux, Mp4DemuxConfig};
use transmux::mux_stage::{MuxInput, MuxOutput};
use transmux::progressive::ProgressiveMuxStage;
use transmux::{DemuxEvent, PlanPass, StreamingTsDemux, TrackSpec, TsDemuxLimits};

/// Limits for damaged and hostile files. The smaller ones are for playing.
const PROFILE: Profile = Profile::Headend;

/// How long the pieces of one track are, before one of another track follows.
const PIECE: Duration = Duration::from_millis(500);

/// Every packet of MPEG-TS starts with it.
const SYNC: u8 = 0x47;

/// Added to the IDs of the tracks in each further file.
const NEXT_FILE: u32 = 0x1_0000;

#[derive(Debug, thiserror::Error)]
pub enum JoinError {
    #[error(transparent)]
    File(#[from] std::io::Error),
    #[error("the parts do not fit together: {0}")]
    Media(#[from] transmux::Error),
    #[error("the parts have no picture")]
    NoPicture,
    #[error("stopped")]
    Stopped,
}

/// Joins files, each of which has the parts of a playlist one after another. The second one has the
/// sound, if it is separate. Needs little memory, and reads everything three times. Ends early when
/// `stop` becomes true.
pub fn join(inputs: &[PathBuf], output: &Path, stop: &AtomicBool) -> Result<(), JoinError> {
    let inputs = &Inputs { files: inputs, stop };
    let mut tracks: Vec<TrackSpec> = Vec::new();
    read(inputs, &mut |event| {
        match event {
            DemuxEvent::TrackAdded(track) => tracks.push(track),
            DemuxEvent::TrackUpdated(track) => {
                if let Some(old) = tracks.iter_mut().find(|old| old.track_id == track.track_id) {
                    *old = track;
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    // Such as the ID3 tags that some servers put into the stream.
    tracks.retain(|track| track.config.is_muxable_in_bmff());
    if !tracks.iter().any(|track| track.config.is_video()) {
        return Err(JoinError::NoPicture);
    }

    let limits = Limits::for_profile(PROFILE);
    let timescale = transmux::rtp::VIDEO_CLOCK_TIMESCALE;
    let mut plan = PlanPass::new(timescale, limits);
    let mut planned = None;
    feed(inputs, &tracks, &mut plan, &mut |plan: OwnedPlan| {
        planned = Some(plan);
        Ok(())
    })?;
    let plan = planned.ok_or(JoinError::NoPicture)?;

    let mut file = BufWriter::new(File::create_new(output)?);
    // The index comes last, because adding tags to it is quicker there.
    let interleave = Interleave::ByDuration { millis: PIECE.as_millis() as u32 };
    let layout = Layout::new(false, interleave, Sink::Seekable);
    let mut writer = ProgressiveMuxStage::new(plan, layout, MovieHeader::new(timescale), limits);
    let mut end = 0;
    let mut at = 0;
    feed(inputs, &tracks, &mut writer, &mut |output| {
        let (offset, bytes) = match output {
            MuxOutput::Bytes(bytes) => (end, bytes),
            MuxOutput::BytesAt { offset, bytes } => (offset, bytes),
            _ => return Ok(()),
        };
        if at != offset {
            file.seek(SeekFrom::Start(offset))?;
        }
        file.write_all(&bytes)?;
        at = offset + bytes.len() as u64;
        end = at.max(end);
        Ok(())
    })?;
    file.into_inner().map_err(|error| error.into_error())?.sync_all()?;
    Ok(())
}

pub struct Inputs<'a> {
    pub files: &'a [PathBuf],
    pub stop: &'a AtomicBool,
}

/// Gives some tracks of the files to a stage, and passes on what it makes.
fn feed<S>(
    inputs: &Inputs,
    tracks: &[TrackSpec],
    stage: &mut S,
    write: &mut dyn FnMut(S::Out) -> Result<(), JoinError>,
) -> Result<(), JoinError>
where
    S: for<'a> Stage<In<'a> = MuxInput, Error = transmux::Error>,
{
    for track in tracks {
        stage.feed(MuxInput::Track(Box::new(track.clone())), Instant::ZERO)?;
    }
    read(inputs, &mut |event| {
        let input = match event {
            DemuxEvent::Sample { track_id: track, sample, .. }
                if tracks.iter().any(|spec| spec.track_id == track) =>
            {
                MuxInput::Sample { track, sample }
            }
            DemuxEvent::Discontinuity { track, .. } => MuxInput::Discontinuity { track },
            _ => return Ok(()),
        };
        stage.feed(input, Instant::ZERO)?;
        while let Some(output) = stage.poll() {
            write(output)?;
        }
        Ok(())
    })?;
    stage.finish()?;
    while let Some(output) = stage.poll() {
        write(output)?;
    }
    Ok(())
}

/// Takes files apart.
pub fn read(
    inputs: &Inputs,
    event: &mut dyn FnMut(DemuxEvent) -> Result<(), JoinError>,
) -> Result<(), JoinError> {
    for (index, input) in inputs.files.iter().enumerate() {
        let mut file = File::open(input)?;
        let length = file.metadata()?.len();
        let mut event = |mut one| {
            if inputs.stop.load(Relaxed) {
                return Err(JoinError::Stopped);
            }
            renumber(&mut one, index as u32 * NEXT_FILE);
            event(one)
        };
        read_one(&mut file, length, &mut event)?;
    }
    Ok(())
}

/// Takes one file apart, from its start.
pub fn read_one(
    file: &mut (impl Read + Seek),
    length: u64,
    event: &mut dyn FnMut(DemuxEvent) -> Result<(), JoinError>,
) -> Result<(), JoinError> {
    let mut first = [0];
    file.read_exact(&mut first)?;
    file.rewind()?;
    if first[0] == SYNC { read_ts(file, event) } else { read_mp4(file, length, event) }
}

fn renumber(event: &mut DemuxEvent, offset: u32) {
    let id = match event {
        DemuxEvent::TrackAdded(track) | DemuxEvent::TrackUpdated(track) => &mut track.track_id,
        DemuxEvent::Sample { track_id, .. } => track_id,
        DemuxEvent::Discontinuity { track: Some(track), .. } => track,
        _ => return,
    };
    *id = moved(*id, offset);
}

/// Damaged files can have any number, also the highest one.
fn moved(id: TrackId, offset: u32) -> TrackId {
    TrackId::new(id.value().wrapping_add(offset))
}

fn read_mp4(
    file: &mut (impl Read + Seek),
    length: u64,
    event: &mut dyn FnMut(DemuxEvent) -> Result<(), JoinError>,
) -> Result<(), JoinError> {
    let config = Mp4DemuxConfig::new(Limits::for_profile(PROFILE)).with_total_len(Some(length));
    let mut demux = Mp4Demux::seekable(config);
    Ok(transmux::mp4_demux::drive_read_seek(&mut demux, file, |_, one| event(one))??)
}

fn read_ts(
    file: &mut impl Read,
    event: &mut dyn FnMut(DemuxEvent) -> Result<(), JoinError>,
) -> Result<(), JoinError> {
    let mut demux = StreamingTsDemux::new(TsDemuxLimits::for_profile(PROFILE));
    let mut buffer = vec![0; 1 << 18];
    loop {
        let length = file.read(&mut buffer)?;
        match length {
            0 => demux.finish()?,
            length => demux.feed(&buffer[..length])?,
        }
        while let Some(one) = demux.poll_event() {
            event(one)?;
        }
        if length == 0 {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_the_highest_number_of_a_track() {
        assert_eq!(moved(TrackId::new(u32::MAX), 2).value(), 1);
    }
}
