//! What the example is made of, and the versions this very build got.

/// The lock file of the build, which is another one in a browser.
const LOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.lock"));

pub(crate) const PACKAGES: [&str; 3] = ["pert-ui-bevy", "pert-ui", "bevy"];

/// The version of `package` in the lock file.
pub(crate) fn version(package: &str) -> Option<&'static str> {
    let quoted = |line: &'static str, key: &str| {
        line.strip_prefix(key)?
            .strip_prefix(" = \"")?
            .strip_suffix('"')
    };
    let mut lines = LOCK.lines();
    lines.find(|line| quoted(line, "name") == Some(package))?;
    quoted(lines.next()?, "version")
}
