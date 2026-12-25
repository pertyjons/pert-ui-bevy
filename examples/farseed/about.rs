//! The about page: a window onto the rolling text, with versions and links.

use super::{
    console::{Page, helped},
    crawl::{ABOUT_SIZE, LEAST_SIZE},
};
use pert_ui::{
    ColorRole, CommandKey, CommandScope, FloatingWindow, Icon, KeyChord, KeyCode, Link,
    LinkUnderline, Modifiers, Runtime, SizeLimits, TextStyle, WindowLayer, component::*,
    prelude::*,
};

/// Key of the whole window, whose place [`super::crawl`] looks up.
pub(crate) const FRAME: &str = "about-window";
/// Key of the part of the window that is left to the text.
pub(crate) const OPENING: &str = "opening";

/// The versions this very build was resolved to.
const LOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.lock"));

/// Something the demo is made of.
struct Part {
    package: &'static str,
    repository: &'static str,
}

const PARTS: [Part; 3] = [
    Part {
        package: "pert-ui-bevy",
        repository: "github.com/pertyjons/pert-ui-bevy",
    },
    Part {
        package: "pert-ui",
        repository: "github.com/pertyjons/pert-ui",
    },
    Part {
        package: "bevy",
        repository: "github.com/bevyengine/bevy",
    },
];

/// The version of `package` in the lock file.
pub(crate) fn version(package: &str) -> Option<&'static str> {
    let mut lines = LOCK.lines();
    let quoted = |line: &'static str, key: &str| {
        line.strip_prefix(key)?
            .strip_prefix(" = \"")?
            .strip_suffix('"')
    };
    lines.find(|line| quoted(line, "name") == Some(package))?;
    quoted(lines.next()?, "version")
}

/// The page: a layer in which the window can be moved about.
///
/// Its close button and Escape lead back to the page shown `before`.
pub(crate) fn page(
    ui: &mut Runtime,
    page: &Signal<Page>,
    before: &Signal<Page>,
) -> Result<WindowLayer, RuntimeError> {
    let close = {
        let (page, before) = (page.clone(), before.clone());
        move || page.set(before.get()?)
    };
    let escape = ui.register_command(
        "Close",
        CommandScope::Application,
        vec![KeyChord::new(
            CommandKey::Named(KeyCode::Escape),
            Modifiers::default(),
        )],
        {
            let close = close.clone();
            move |_, _| close()
        },
    )?;
    ui.command_enabled_signal(&escape, page.map(|page| *page == Page::About)?)?;
    let button = Button::icon(Icon::Close, "Close", move |_| close()).frameless();

    let bar = |content: Element| {
        Container::new(content)
            .background_role(ColorRole::SurfaceContainer)
            .border_role(ColorRole::PanelBorder)
    };
    let title = Label::new("ABOUT")
        .format(TextStyle::MonospaceCaption)
        .color_role(ColorRole::Primary);
    let title = bar(Row::new([
        title.key("name"),
        Label::new("").key("rest").with_grow(1),
        helped(button, "Close (Esc)").key("close"),
    ])
    .key("line"))
    .padding_x(12)
    .padding_y(0);
    let parts = Row::new(PARTS.map(|part| part_of_the_demo(&part))).gap(12);
    let content = Column::new([
        Opening.key(OPENING).with_grow(1),
        bar(parts.key("parts")).padding(10).key("facts"),
    ])
    .align(Align::Stretch)
    .gap(0);
    let [width, height] = ABOUT_SIZE;
    let window = FloatingWindow::new(ui, FRAME, "About Farseed", content.key("about"))
        .decorated(false)
        .drag_area(title.key("title-bar"))
        .size_limits(SizeLimits::new(
            Size::from(LEAST_SIZE),
            Constraints::default(),
        )?)
        .position(Point::new(200.0, 40.0)?)?
        .initial_size(Size::from([width, height]))?;
    Ok(WindowLayer::new([window]))
}

/// Name and version, above the link to the source.
fn part_of_the_demo(part: &Part) -> Element {
    let version = version(part.package).unwrap_or("of unknown version");
    let url = format!("https://{}", part.repository);
    let help = format!("Open {url} in the browser");
    let link = Link::new(part.repository, move |_| {
        webbrowser::open(&url).map_err(|error| ApplicationError::new(error).into())
    })
    .style(TextStyle::Caption)
    .underline(LinkUnderline::Always);
    Column::new([
        Label::new(format!("{} {version}", part.package)).key("version"),
        Tooltip::new(link.key("link"), help).key("source"),
    ])
    .align(Align::Center)
    .gap(2)
    .key(part.package)
    .with_grow(1)
}

/// Clear, so that the scene behind the panels shows, with a line at each side.
struct Opening;

impl Component for Opening {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(200.0),
            space.height().unwrap_or(120.0),
        )?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let (size, line) = (p.size(), p.color(ColorRole::PanelBorder));
        for x in [0.0, size.width() - 1.0] {
            p.fill_rect(Rect::new(x, 0.0, 1.0, size.height())?, line);
        }
        Ok(())
    }
}
