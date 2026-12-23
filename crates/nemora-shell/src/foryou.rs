//! Home's "For you" (PLAN/19): the smart lists and the mix of the day, from `nemora_core::smartlists`.
//! The mix is kept for its day in `settings_device` (`home.mix`), so it stays the same until
//! tomorrow or until the user asks for a new one.

use nemora_core::db::Db;
use nemora_core::rediscover;
use nemora_core::shuffle::{Options, Prepared};
pub use nemora_core::smartlists::SmartList;
use nemora_core::smartlists::{self, Inputs, List, Mix};
use nemora_core::tastemap::TasteMap;

use crate::app::App;
use crate::commands::{Res, fail};
use crate::tastemap::TasteMapCache;

const MIX_KEY: &str = "home.mix";

/// Rediscover is the one of `today` from here on, kept before anything reads it. Whether it was
/// made now.
pub fn begin_rediscover(app: &App, today: &str) -> Res<bool> {
    if rediscover::is_of(&app.read(), today).map_err(fail)? {
        return Ok(false);
    }
    // Asked again by whoever writes: two may have found the day without a list. Kept quietly, as
    // the mix is.
    app.write_quiet(|db| db.with_write_tx(|db| rediscover::begin_day(db, today))).map_err(fail)
}

fn inputs(
    app: &App,
    cache: &TasteMapCache,
    today: &str,
    options: Option<Options>,
    intensity: Option<f64>,
) -> Res<Inputs> {
    begin_rediscover(app, today)?;
    let prepared = app.derived("shuffle", nemora_core::shuffle::prepare).map_err(fail)?;
    let map = cache.snapshot(app);
    inputs_of(&app.read(), &prepared, map.as_ref(), options, intensity)
}

fn inputs_of(
    db: &Db,
    prepared: &Prepared,
    map: Option<&TasteMap>,
    options: Option<Options>,
    intensity: Option<f64>,
) -> Res<Inputs> {
    let now = nemora_core::time::now_ms();
    let options = options.unwrap_or_default();
    let weights =
        nemora_core::shuffle::weights_prepared(db, prepared, &[], intensity.unwrap_or(0.6), &options).map_err(fail)?;
    smartlists::stored_inputs(db, weights, map, rediscover::kept(db), now).map_err(fail)
}

fn lists(inputs: &Inputs) -> Vec<SmartList> {
    List::ALL
        .into_iter()
        .map(|id| SmartList { id, entries: smartlists::list(inputs, id) })
        .filter(|l| !l.entries.is_empty())
        .collect()
}

/// The [`smart_lists`] of a profile that is only read, without its taste map.
pub fn lists_of(db: &Db) -> Res<Vec<SmartList>> {
    let prepared = nemora_core::shuffle::prepare(db).map_err(fail)?;
    Ok(lists(&inputs_of(db, &prepared, None, None, None)?))
}

/// The smart lists that have songs, in their order (Rediscover first).
pub async fn smart_lists(
    app: &App,
    cache: &TasteMapCache,
    options: Option<Options>,
    intensity: Option<f64>,
) -> Res<Vec<SmartList>> {
    let today = crate::clock::local_day();
    Ok(lists(&inputs(app, cache, &today, options, intensity)?))
}

/// The mix made last, whatever its day.
pub fn kept_mix(db: &Db) -> Option<Mix> {
    let kept = nemora_core::settings::device(db, MIX_KEY).ok().flatten()?;
    serde_json::from_value(kept).ok()
}

/// The mix of `today` (the view's local day): the one kept for the day, or a new one when there is
/// none yet or `fresh` (New mix).
pub async fn mix_of_day(
    app: &App,
    cache: &TasteMapCache,
    today: String,
    fresh: Option<bool>,
    options: Option<Options>,
    intensity: Option<f64>,
) -> Res<Mix> {
    let kept = kept_mix(&app.read());
    let fresh = fresh.unwrap_or(false);
    if let Some(mix) = &kept
        && mix.day == today
        && !fresh
        && !mix.songs.is_empty()
    {
        return Ok(mix.clone());
    }
    let round = kept.as_ref().filter(|m| m.day == today).map_or(0, |m| m.round + 1);
    let inputs = inputs(app, cache, &today, options, intensity)?;
    let mix = smartlists::mix(&inputs, &today, round);
    let value = serde_json::to_value(&mix).map_err(fail)?;
    // Kept quietly: nothing else reads it, so no list or derived value has to be dropped.
    app.write_quiet(|db| nemora_core::settings::set_device(db, MIX_KEY, &value)).map_err(fail)?;
    Ok(mix)
}

/// Stats > Insights (PLAN/20 D3): what the history supports, in Stats' order.
pub async fn stats_insights(app: &App, cache: &TasteMapCache) -> Res<Vec<nemora_core::insights::Insight>> {
    let map = cache.snapshot(app);
    let now = nemora_core::time::now_ms();
    let history = nemora_core::insights::stored(&app.read(), map.as_ref(), now).map_err(fail)?;
    Ok(nemora_core::insights::all(&history))
}
