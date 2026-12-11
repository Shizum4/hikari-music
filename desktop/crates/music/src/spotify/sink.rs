
use std::time::Duration;

use librespot_playback::audio_backend::{Sink, SinkError, SinkResult};
use librespot_playback::convert::Converter;
use librespot_playback::decoder::AudioPacket;
use librespot_playback::{NUM_CHANNELS, SAMPLE_RATE};
use tokio::sync::mpsc::UnboundedSender;

use crate::audio::Chain;
use crate::sink::{Cue, Paced, packet, watch_for_output};

pub struct OutputSink {
    paced: Paced,
}

impl OutputSink {
    pub fn boxed(cue: Cue, chain: Chain, changed: UnboundedSender<()>) -> Box<dyn Sink> {
        match Paced::open(cue.clone(), chain, changed.clone()) {
            Ok(paced) => Box::new(Self { paced }),
            Err(error) => {
                log::error!("sink: cannot open an output device: {error:#}");
                watch_for_output(changed);
                Box::new(Silence(cue))
            }
        }
    }
}

impl Sink for OutputSink {
    fn start(&mut self) -> SinkResult<()> {
        self.paced
            .fit(SAMPLE_RATE)
            .and_then(|()| self.paced.play())
            .map_err(|error| SinkError::OnWrite(error.to_string()))
    }

    fn stop(&mut self) -> SinkResult<()> {
        self.paced.pause();
        Ok(())
    }

    fn write(&mut self, packeted: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        let samples = packeted
            .samples()
            .map_err(|error| SinkError::OnWrite(error.to_string()))?;
        let samples = converter.f64_to_f32(samples);
        let Some(samples) = packet(&samples, NUM_CHANNELS as u16, SAMPLE_RATE) else {
            return Ok(());
        };
        self.paced
            .write(samples)
            .map_err(|error| SinkError::OnWrite(error.to_string()))?;
        while self.paced.full() && !self.paced.drained() {
            if self.paced.output_changed() {
                return Err(SinkError::OnWrite(self.paced.disconnected().to_string()));
            }
            std::thread::sleep(Paced::poll());
        }
        Ok(())
    }
}

struct Silence(Cue);

impl Sink for Silence {
    fn write(&mut self, packeted: AudioPacket, _converter: &mut Converter) -> SinkResult<()> {
        if let Ok(samples) = packeted.samples() {
            std::thread::sleep(lasts(samples.len()));
        }
        self.0.admit();
        Ok(())
    }
}

fn lasts(samples: usize) -> Duration {
    Duration::from_secs_f64(samples as f64 / f64::from(NUM_CHANNELS as u32 * SAMPLE_RATE))
}
