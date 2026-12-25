//! How many frames the example shows each second, as a number and on a gauge.

use pert_ui::{
    ApplicationError, ColorRole, Element, ParameterSpec, Runtime, RuntimeError, TextStyle,
    live::{
        Capacity, Delivery, PublishOutcome, SeriesConfig, SeriesEndpoint, Timestamp, series_bridge,
    },
    prelude::{Align, Column, Container, IntoElement, Label, Row, Signal, Size},
};
use pert_ui_extras::Gauge;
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
    number: Signal<String>,
    time: Signal<String>,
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
        let shown = Gauge::new(source, scale).bands(bands);
        let rate = Self {
            count: Count::default(),
            number: ui.signal("– fps".to_owned()),
            time: ui.signal("– ms".to_owned()),
            gauge,
            readings: 0,
        };
        let text =
            |signal: &Signal<String>| Label::new(signal.read_only()).style(TextStyle::Monospace);
        let texts = Row::new([
            text(&rate.number).key("number"),
            Element::spacer("space"),
            text(&rate.time).key("time"),
        ]);
        let shown = Container::new(shown.key("gauge")).preferred_size(Size::new(150.0, 24.0)?);
        let content = Column::new([texts.key("texts"), shown.key("scale")])
            .align(Align::Stretch)
            .gap(4);
        Ok((rate, content.key("rate")))
    }

    /// Counts a frame, and shows a new reading now and then.
    pub(crate) fn count(&mut self, time: Duration) -> Result<(), RuntimeError> {
        let Some(mean) = self.count.add(time) else {
            return Ok(());
        };
        let seconds = mean.as_secs_f32();
        self.number.set(format!("{:.0} fps", 1.0 / seconds))?;
        self.time.set(format!("{:.1} ms", seconds * 1000.0))?;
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
