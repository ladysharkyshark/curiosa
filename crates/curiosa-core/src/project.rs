//! Where Curiosa is on the web, for the pages about it in the apps.

/// The source code.
pub const SOURCE: &str = env!("CARGO_PKG_REPOSITORY");
/// What changed in each version.
pub const NEWS: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
/// Where someone reports a problem.
pub const PROBLEM: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new/choose");
/// The same for problems that put people at risk. Not everyone can read those.
pub const SECURITY: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/security/advisories/new");
