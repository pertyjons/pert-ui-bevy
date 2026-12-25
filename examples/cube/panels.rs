//! The four panels on the sides of the cube, in one `pert-ui` tree.

use super::{
    shape::{Shape, Side},
    theme::{self, GLOW, Light, PANEL_SHAPE},
};
use bevy::math::Vec2;
use pert_ui::{
    ApplicationError, ColorRole, FontSource, Length, PaintRole, Parameter, ParameterHost,
    ParameterId, ParameterSpec, PointerEvent, PointerKind, Runtime, RuntimeError, Slider,
    prelude::{
        Align, Button, Column, Container, Element, IntoElement, Label, Point, Row, Signal, Size,
        TextStyle, Toggle,
    },
};
use pert_ui_bevy::{PertUiBevyError, PertUiHost};
use pert_ui_extras::{ArcOrigin, Knob, KnobVariant};
use std::{collections::HashMap, rc::Rc};

/// Width and height of each panel, in logical pixels.
pub(crate) const PANEL: f32 = 320.0;

/// What a slider changes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Setting {
    Twist,
    Swirl,
    Roundness,
    Pulse,
    Hue,
    Strength,
    Glow,
    Speed,
    Tilt,
    Bounce,
    Metal,
    Shine,
    Glass,
}

impl Setting {
    pub(crate) const ALL: [Self; 13] = [
        Self::Twist,
        Self::Swirl,
        Self::Roundness,
        Self::Pulse,
        Self::Hue,
        Self::Strength,
        Self::Glow,
        Self::Speed,
        Self::Tilt,
        Self::Bounce,
        Self::Metal,
        Self::Shine,
        Self::Glass,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Twist => "Twist",
            Self::Swirl => "Swirl",
            Self::Roundness => "Roundness",
            Self::Pulse => "Pulse",
            Self::Hue => "Hue",
            Self::Strength => "Strength",
            Self::Glow => "Glow",
            Self::Speed => "Speed",
            Self::Tilt => "Tilt",
            Self::Bounce => "Bounce",
            Self::Metal => "Metal",
            Self::Shine => "Shine",
            Self::Glass => "Glass",
        }
    }

    const fn unit(self) -> &'static str {
        match self {
            Self::Hue | Self::Tilt => "°",
            _ => "%",
        }
    }

    /// Lowest, highest and first value.
    const fn range(self) -> (f32, f32, f32) {
        match self {
            Self::Twist => (-100.0, 100.0, 30.0),
            Self::Swirl => (-100.0, 100.0, 0.0),
            Self::Roundness => (0.0, 100.0, 12.0),
            Self::Pulse | Self::Bounce | Self::Glow | Self::Glass => (0.0, 100.0, 0.0),
            Self::Hue => (0.0, 360.0, 205.0),
            Self::Strength => (0.0, 100.0, 70.0),
            Self::Speed => (0.0, 100.0, 35.0),
            Self::Tilt => (-30.0, 30.0, 8.0),
            Self::Metal => (0.0, 100.0, 30.0),
            Self::Shine => (0.0, 100.0, 65.0),
        }
    }
}

struct Dial {
    parameter: Parameter<f32>,
    host: ParameterHost<f32>,
}

/// Everything the panels change.
#[derive(Clone)]
pub(crate) struct Settings {
    dials: Rc<HashMap<Setting, Dial>>,
    pub(crate) spinning: Signal<bool>,
    /// Whether it spins the other way.
    pub(crate) reversed: Signal<bool>,
}

impl Settings {
    fn new(ui: &mut Runtime) -> Result<Self, RuntimeError> {
        let mut dials = HashMap::new();
        for (setting, number) in Setting::ALL.into_iter().zip(1..) {
            let id = ParameterId::new(1, number, "setting")?;
            let (low, high, first) = setting.range();
            let spec = ParameterSpec::new(setting.label(), low, high, first)?;
            let (parameter, host) = ui.parameter(id, spec)?;
            dials.insert(setting, Dial { parameter, host });
        }
        Ok(Self {
            dials: Rc::new(dials),
            spinning: ui.signal(true),
            reversed: ui.signal(false),
        })
    }

    /// The value of a setting, also while its slider is dragged.
    pub(crate) fn get(&self, setting: Setting) -> Result<f32, RuntimeError> {
        match self.dials.get(&setting) {
            Some(dial) => Ok(dial.parameter.snapshot().get()?.effective),
            None => Ok(setting.range().2),
        }
    }

    /// The value from 0, or -1, to 1.
    pub(crate) fn share(&self, setting: Setting) -> Result<f32, RuntimeError> {
        Ok(self.get(setting)? / setting.range().1)
    }

    fn set(&self, setting: Setting, value: f32) -> Result<(), RuntimeError> {
        match self.dials.get(&setting) {
            Some(dial) => dial.host.write_base(value),
            None => Ok(()),
        }
    }

    fn reset(&self) -> Result<(), RuntimeError> {
        for setting in Setting::ALL {
            self.set(setting, setting.range().2)?;
        }
        self.spinning.set(true)?;
        self.reversed.set(false)
    }

    /// Another shape and color, each different from the one before.
    fn surprise(&self) -> Result<(), RuntimeError> {
        // Steps by the golden ratio spread well and never repeat.
        let hue = (self.get(Setting::Hue)? + 222.5) % 360.0;
        self.set(Setting::Hue, hue)?;
        for (setting, turns) in [
            (Setting::Twist, 3.0),
            (Setting::Swirl, 7.0),
            (Setting::Roundness, 11.0),
        ] {
            let (low, high, _) = setting.range();
            let share = (hue / 360.0 * turns).fract();
            // Not to the ends, where the panels are hard to read.
            self.set(setting, (low + (high - low) * share) * 0.7)?;
        }
        Ok(())
    }

    /// The light of the panels, in the color of the cube.
    pub(crate) fn light(&self) -> Result<Light, RuntimeError> {
        Ok(Light::new(
            self.get(Setting::Hue)?,
            self.share(Setting::Strength)?,
        ))
    }

    pub(crate) fn shape(&self, phase: f32) -> Result<Shape, RuntimeError> {
        Ok(Shape {
            twist: self.share(Setting::Twist)?,
            swirl: self.share(Setting::Swirl)?,
            roundness: self.share(Setting::Roundness)?,
            pulse: self.share(Setting::Pulse)?,
            phase,
        })
    }

    fn slider(&self, setting: Setting) -> Result<Element, RuntimeError> {
        let Some(dial) = self.dials.get(&setting) else {
            return Ok(Element::spacer(setting.label()));
        };
        let slider = Slider::new(dial.parameter.clone())
            .show_value(true)
            .unit(setting.unit())
            .decimal_places(0)
            .map_err(ApplicationError::new)?;
        Ok(Row::new([
            Container::new(Label::new(setting.label()).key("label"))
                .preferred_size(Size::new(84.0, 20.0)?)
                .key("name"),
            slider.key("slider").with_grow(1),
        ])
        .align(Align::Center)
        .gap(8)
        .key(setting.label()))
    }

    /// A setting as a knob below its name.
    fn knob(&self, setting: Setting) -> Result<Element, RuntimeError> {
        let Some(dial) = self.dials.get(&setting) else {
            return Ok(Element::spacer(setting.label()));
        };
        let knob = Knob::new(dial.parameter.clone())
            .variant(KnobVariant::Orbit)
            .arc_origin(match setting {
                // Shows how far it leans, and which way.
                Setting::Tilt => ArcOrigin::Default,
                _ => ArcOrigin::Minimum,
            })
            .diameter(Length::from_u16(72))
            .show_value(true)
            .unit(setting.unit())
            .decimal_places(0)
            .map_err(ApplicationError::new)?;
        Ok(
            Column::new([Label::new(setting.label()).key("label"), knob.key("knob")])
                .align(Align::Center)
                .gap(6)
                .key(setting.label())
                .with_grow(1),
        )
    }
}

/// The panels and what they are drawn from.
pub(crate) struct Panels {
    pub(crate) host: PertUiHost,
    pub(crate) settings: Settings,
    #[cfg(test)]
    pub(crate) root: pert_ui::WidgetId,
}

impl Panels {
    pub(crate) fn new(fonts: FontSource) -> Result<Self, PertUiBevyError> {
        let mut host = PertUiHost::new(fonts);
        host.sync_viewport(PANEL as u32 * 4, PANEL as u32, 1.0)?;
        let ui = host.runtime_mut();
        theme::write(ui)?;
        let settings = Settings::new(ui)?;
        settings.light()?.shine(ui)?;
        let panels = Side::ALL
            .map(|side| panel(side, &settings))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        let root = ui.mount_tree(Row::new(panels).align(Align::Stretch).key("panels"))?;
        #[cfg(not(test))]
        drop(root);
        Ok(Self {
            host,
            settings,
            #[cfg(test)]
            root,
        })
    }

    /// Passes on what the pointer does at `place` on a side.
    pub(crate) fn point(
        &mut self,
        side: Side,
        place: Vec2,
        kind: PointerKind,
    ) -> Result<(), PertUiBevyError> {
        if !matches!(kind, PointerKind::Move) {
            // Keeps the clock right, or two slow clicks would look like one
            // double-click.
            self.host.tick_now()?;
        }
        let at = Point::new(
            (f32::from(side.column()) + place.x) * PANEL,
            place.y * PANEL,
        )?;
        self.host
            .runtime_mut()
            .pointer_input(PointerEvent::new(at, kind))?;
        Ok(())
    }
}

fn panel(side: Side, settings: &Settings) -> Result<Element, RuntimeError> {
    let (title, changed): (_, &[Setting]) = match side {
        Side::Shape => (
            "Shape",
            &[
                Setting::Twist,
                Setting::Swirl,
                Setting::Roundness,
                Setting::Pulse,
            ],
        ),
        Side::Color => ("Color", &[Setting::Hue, Setting::Strength, Setting::Glow]),
        Side::Motion => ("Motion", &[Setting::Speed, Setting::Tilt, Setting::Bounce]),
        Side::Surface => ("Surface", &[Setting::Metal, Setting::Shine, Setting::Glass]),
    };
    let mut rows = vec![
        Label::new(title)
            .format(TextStyle::Heading)
            .color_role(ColorRole::Primary)
            .key("title"),
    ];
    if side == Side::Motion {
        let knobs = changed.iter().map(|setting| settings.knob(*setting));
        let knobs = knobs.collect::<Result<Vec<_>, _>>()?;
        rows.push(Row::new(knobs).key("knobs"));
    } else {
        for setting in changed {
            rows.push(settings.slider(*setting)?);
        }
    }
    rows.push(Element::spacer("space"));
    let action = |label: &str, act: fn(&Settings) -> Result<(), RuntimeError>| {
        let settings = settings.clone();
        Button::new(label, move |_| act(&settings)).key(label)
    };
    rows.push(match side {
        Side::Shape => action("Straighten", |settings| {
            for setting in [Setting::Twist, Setting::Swirl, Setting::Pulse] {
                settings.set(setting, 0.0)?;
            }
            Ok(())
        }),
        Side::Color => action("Surprise me", Settings::surprise),
        Side::Motion => Row::new([
            Toggle::new(settings.spinning.clone(), "Spin")
                .key("spin")
                .with_grow(1),
            action("Turn around", |settings| {
                settings.reversed.set(!settings.reversed.get()?)
            }),
        ])
        .align(Align::Center)
        .gap(8)
        .key("spinning"),
        Side::Surface => action("Reset everything", Settings::reset),
    });
    let content = Column::new(rows).align(Align::Stretch).gap(10);
    let glass = Container::new(content.key("content"))
        .background_paint_role(PaintRole::PanelBackground)
        .clip_shape(PANEL_SHAPE)
        .border_role(ColorRole::PanelBorder)
        .shadow_role(GLOW, ColorRole::Shadow)
        .padding(16);
    // The cube shows around the glass.
    Ok(Container::new(glass.key("glass"))
        .preferred_size(Size::new(PANEL, PANEL)?)
        .padding(20)
        .key(title)
        .with_grow(1))
}
