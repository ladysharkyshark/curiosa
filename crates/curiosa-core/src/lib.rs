//! Everything in Curiosa that is not user interface. So far, that is running the plugins that add
//! sites, and the HTTP client that they use.
//!
//! ```no_run
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let core = curiosa_core::Core::load(&["/usr/lib/curiosa/plugins"]).await?;
//! for site in core.sites() {
//!     let page = site.home(None).await?;
//!     println!("{}: {} videos", site.info().name, page.items.len());
//! }
//! # Ok(())
//! # }
//! ```

mod core;
mod hosts;
mod http;
mod plugin;
mod stream;

pub use core::{Core, StartError};
pub use http::{Browser, Cookies, Fetch, Request, Response};
pub use plugin::{CallError, LoadError, Plugin, Runtime};

/// The data that plugins return.
pub mod types {
    pub use crate::plugin::bindings::curiosa::plugin::http::Method;
    pub use crate::plugin::bindings::curiosa::plugin::types::*;
}
