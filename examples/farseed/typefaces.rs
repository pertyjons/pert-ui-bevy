//! The typefaces of the demo, all under the SIL Open Font License.

use pert_ui::{FontData, FontRole, Runtime, RuntimeError};

/// Makes the demo look the same everywhere. These typefaces are
/// part of the program. There are no others, so characters they do not have are
/// shown as missing.
pub(crate) fn apply(ui: &Runtime) -> Result<(), RuntimeError> {
    let faces = [
        // Its cut corners match those of the panels.
        (
            FontRole::Body,
            FontData::from_static(include_bytes!("../assets/fonts/ChakraPetch-Medium.ttf")),
        ),
        (
            FontRole::Monospace,
            FontData::from_static(include_bytes!("../assets/fonts/ShareTechMono-Regular.ttf")),
        ),
        // Too wide for anything longer than a heading.
        (
            FontRole::Heading,
            FontData::from_static(include_bytes!("../assets/fonts/Michroma-Regular.ttf")),
        ),
    ];
    let fonts = ui.fonts();
    for (role, face) in faces {
        fonts.set_default(role, fonts.register(face)?)?;
    }
    Ok(())
}
