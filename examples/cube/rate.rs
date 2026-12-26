//! How many frames the example shows each second, as a number and on a gauge.

use pert_ui::{
    ApplicationError, ColorRole, Element, ParameterSpec, Runtime, RuntimeError,
    live::{
        Capacity, Delivery, PublishOutcome, SeriesConfig, SeriesEndpoint, Timestamp, series_bridge,
    },
    prelude::{Container, IntoElement, Size},
};
use pert_ui_extras::{Gauge, GaugeStyle};
use std::time::Duration;

/// How long frames are counted for each reading.
const WINDOW: Duration = Duration::from_millis(500);
/// Highest rate on the gauge. The number also shows higher ones.
const FASTEST: f32 = 120.0;

/// Frames since the last reading.
#[derive(Debug, Default)]
pub(crate) struct Count {
    frames: u16,
    time: Duration,
}

impl Count {
    /// Adds a frame that took `time`. Gives the mean time of a frame once enough
    /// have been counted, and starts over.
    pub(crate) fn add(&mut self, time: Duration) -> Option<Duration> {
        self.frames = self.frames.saturating_add(1);
        self.time += time;
        if self.time < WINDOW {
            return None;
        }
        let Self { frames, time } = std::mem::take(self);
        Some(time / u32::from(frames))
    }
}

/// The main thread's end of the panel.
pub(crate) struct Rate {
    count: Count,
    gauge: SeriesEndpoint<f32>,
    readings: u64,
}

impl Rate {
    /// Also gives the content of the panel.
    pub(crate) fn new(ui: &mut Runtime) -> Result<(Self, Element), RuntimeError> {
        let (gauge, readings) = series_bridge(SeriesConfig::new(Capacity::new(8)?));
        let source = ui.series_source(readings, Delivery::Polled);
        let scale = ParameterSpec::new("Frames per second", 0.0, FASTEST, 0.0)?;
        let bands = [
            (scale.normalize(&0.0)?, ColorRole::Error),
            (scale.normalize(&30.0)?, ColorRole::Warning),
            (scale.normalize(&50.0)?, ColorRole::Success),
        ];
        let shown = Gauge::new(source, scale)
            .bands(bands)
            .style(GaugeStyle::Dial)
            .glide(Duration::from_millis(180))
            .readout(|fps| {
                // The gauge also formats the zero endpoint of the scale.
                if fps == 0.0 {
                    "0".to_owned()
                } else {
                    format!("{fps:.0} fps  {:.1} ms", 1000.0 / fps)
                }
            });
        let rate = Self {
            count: Count::default(),
            gauge,
            readings: 0,
        };
        let content = Container::new(shown.key("gauge").with_pass_through(true))
            .preferred_size(Size::new(150.0, 98.0)?);
        Ok((rate, content.key("rate")))
    }

    /// Counts a frame, and shows a new reading now and then.
    pub(crate) fn count(&mut self, time: Duration) -> Result<(), RuntimeError> {
        let Some(mean) = self.count.add(time) else {
            return Ok(());
        };
        let seconds = mean.as_secs_f32();
        self.readings += 1;
        let outcome = self
            .gauge
            .publish(1.0 / seconds, Timestamp::new(self.readings));
        match outcome {
            // The next reading makes up for a lost one.
            PublishOutcome::Accepted | PublishOutcome::Overflowed => Ok(()),
            _ => Err(ApplicationError::new(std::io::Error::other(format!(
                "the gauge took no reading: {outcome:?}"
            )))
            .into()),
        }
    }
}
