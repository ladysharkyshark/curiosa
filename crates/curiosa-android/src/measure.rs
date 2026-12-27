//! Measures how plugins run on this phone.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use curiosa_core::types::{Error, Features, Query, SettingKind};
use curiosa_core::{CallError, Cookies, Plugin, Runtime, SettingValue};
use wasmtime::{Cache, CacheConfig, Config};

use crate::saved::Saved;

/// How often a call is measured. The one in the middle counts.
const CALLS: usize = 11;

/// How wasmtime runs a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Way {
    /// Compiled for the processor, as on Linux.
    Compiled,
    /// The same, but it doesn't use signals to notice errors of plugins.
    WithoutSignals,
    /// Compiled for wasmtime's interpreter, which needs no executable memory.
    Interpreted,
}

/// A plugin, and what its site answers.
#[derive(Debug, uniffi::Record)]
pub struct PluginFiles {
    /// Only for the results.
    pub name: String,
    /// The compiled plugin.
    pub wasm: Vec<u8>,
    /// The files in its `tests` folder, by name.
    pub pages: HashMap<String, String>,
}

/// One result.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Measured {
    /// What was tried.
    pub what: String,
    /// How long it took.
    pub milliseconds: f64,
    /// Why it isn't as it should be.
    pub problem: Option<String>,
}

/// Why nothing could be measured.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MeasureError {
    /// wasmtime does not work this way here.
    #[error("wasmtime doesn't start: {reason}")]
    Runtime {
        /// What it says.
        reason: String,
    },
}

fn no_runtime(error: impl std::fmt::Display) -> MeasureError {
    MeasureError::Runtime { reason: format!("{error:#}") }
}

/// Loads each plugin and calls it with its saved pages. Takes some seconds, or longer if the phone is slow.
///
/// With a folder for the `cache`, compiled plugins are kept there, so the second time is faster.
#[uniffi::export]
pub fn measure_plugins(
    way: Way,
    cache: Option<String>,
    plugins: Vec<PluginFiles>,
) -> Result<Vec<Measured>, MeasureError> {
    let runtime = runtime(way, cache.map(Into::into))?;
    let tokio = tokio::runtime::Runtime::new().map_err(no_runtime)?;
    let mut results = Vec::new();
    for files in plugins {
        tokio.block_on(measure(&runtime, files, &mut results));
    }
    Ok(results)
}

/// Lets the test plugin crash, take too much memory and never stop, which must not harm the app.
#[uniffi::export]
pub fn measure_errors(way: Way, wasm: Vec<u8>) -> Result<Vec<Measured>, MeasureError> {
    let runtime = runtime(way, None)?;
    let tokio = tokio::runtime::Runtime::new().map_err(no_runtime)?;
    let nothing =
        Arc::new(Saved { pages: vec![], video: "".into(), creator: "".into(), server: None });
    tokio.block_on(async {
        let start = Instant::now();
        let plugin = match runtime.load(wasm, nothing).await {
            Ok(plugin) => plugin,
            Err(error) => {
                return Ok(vec![result("load", start.elapsed(), Some(error.to_string()))]);
            }
        };
        let mut results = Vec::new();
        for words in ["panic", "memory", "loop"] {
            let start = Instant::now();
            let error = plugin.search(query(words), None).await.err();
            let expected = matches!(
                (words, &error),
                ("panic", Some(CallError::Crashed(_)))
                    | ("memory", Some(CallError::TooMuchMemory))
                    | ("loop", Some(CallError::TooMuchWork))
            );
            let problem = (!expected).then(|| format!("it says {error:?}"));
            results.push(result(words, start.elapsed(), problem));
        }
        Ok(results)
    })
}

/// Panics, to see that the app gets an exception instead of a crash.
#[uniffi::export]
pub fn panic_on_purpose() {
    panic!("on purpose")
}

fn runtime(way: Way, cache: Option<PathBuf>) -> Result<Runtime, MeasureError> {
    let mut config = Config::new();
    match way {
        Way::Compiled => {}
        Way::WithoutSignals => {
            config.signals_based_traps(false);
        }
        Way::Interpreted => {
            config.target("pulley64").map_err(no_runtime)?;
        }
    }
    if let Some(folder) = cache {
        let mut cache = CacheConfig::new();
        cache.with_directory(folder);
        config.cache(Some(Cache::new(cache).map_err(no_runtime)?));
    }
    Runtime::with_config(config).map_err(no_runtime)
}

fn result(what: impl Into<String>, time: Duration, problem: Option<String>) -> Measured {
    Measured { what: what.into(), milliseconds: time.as_secs_f64() * 1000.0, problem }
}

fn query(text: &str) -> Query {
    Query {
        text: text.into(),
        sort: None,
        min_duration: None,
        max_duration: None,
        uploaded_after: None,
        min_height: None,
        filters: vec![],
    }
}

async fn measure(runtime: &Runtime, files: PluginFiles, results: &mut Vec<Measured>) {
    let PluginFiles { name, wasm, pages } = files;
    let Some(saved) = Saved::read(&pages).map(Arc::new) else {
        let problem = "its saved pages are not complete".to_owned();
        return results.push(result(name, Duration::ZERO, Some(problem)));
    };
    let start = Instant::now();
    let plugin = runtime.load(wasm, saved.clone()).await;
    let problem = plugin.as_ref().err().map(ToString::to_string);
    results.push(result(format!("{name}: load"), start.elapsed(), problem));
    let Ok(plugin) = plugin else { return };
    let plugin = set_up(plugin, &saved);

    let video = async || plugin.video(saved.video.clone()).await.map(drop);
    results.push(call(format!("{name}: video"), video).await);
    let search = async || plugin.search(query("a"), None).await.map(drop);
    results.push(call(format!("{name}: search"), search).await);
    let creator = async || plugin.creator_videos(saved.creator.clone(), None).await.map(drop);
    results.push(call(format!("{name}: creator"), creator).await);
}

/// Enters the server and logs in, for plugins that need it.
fn set_up(plugin: Plugin, saved: &Saved) -> Plugin {
    let Some(server) = &saved.server else { return plugin };
    let setting = plugin.info().settings.iter().find(|s| matches!(s.kind, SettingKind::Server));
    let values = setting.map(|s| (s.id.clone(), SettingValue::Server(server.clone())));
    let plugin = plugin.with_settings(&values.into_iter().collect());
    match plugin.server() {
        Some(server) if plugin.info().features.contains(Features::NEEDS_ACCOUNT) => {
            plugin.logged_in(Cookies::with_token(server, "1"))
        }
        _ => plugin,
    }
}

/// The time in the middle of several calls.
async fn call(what: String, call: impl AsyncFn() -> Result<(), CallError>) -> Measured {
    let mut times = Vec::with_capacity(CALLS);
    for _ in 0..CALLS {
        let start = Instant::now();
        match call().await {
            Ok(()) => times.push(start.elapsed()),
            // Not every site has everything.
            Err(CallError::Site(Error::Unsupported)) => {
                return result(what + " (not on this site)", start.elapsed(), None);
            }
            Err(error) => return result(what, start.elapsed(), Some(error.to_string())),
        }
    }
    times.sort();
    result(what, times[CALLS / 2], None)
}
