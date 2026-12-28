//! A startup result is only a hint. It cannot replace a cached package, supply an
//! asset or interrupt a manual GitHub check.
use super::{Cache, Github, Job, Platform, feed, release};
use crate::Resona;
use gpui::{AppContext, Context};
use semver::Version;
use std::{io::Read, time::Duration};
use url::Url;

pub(super) const DEFAULT_ORIGIN: &str = "https://devos.run/resona";

impl Resona {
    pub(super) fn check_on_launch(&self, cx: &mut Context<Self>) {
        let cache = Cache::new(self.profile.path(), Platform::current());
        let task = cx.background_spawn(async move {
            let origin = std::env::var_os("RESONA_DISABLE_UPDATE_STATS")
                .is_none()
                .then(|| {
                    option_env!("RESONA_UPDATE_ORIGIN")
                        .filter(|value| !value.is_empty())
                        .unwrap_or(DEFAULT_ORIGIN)
                });
            check(&cache, origin, request, &mut Github::Public)
        });
        cx.spawn(async move |this, cx| {
            if let Some(version) = task.await {
                let _ = this.update(cx, |app, cx| {
                    // A manual check may have finished while the service was slow.
                    if app.updates.latest.is_none() {
                        app.updates.latest = Some(version);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}

fn endpoint(origin: &str) -> Option<Url> {
    let mut url = Url::parse(origin).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(["v1", "latest"]);
    Some(url)
}

fn request(url: &Url, daily: bool) -> Option<String> {
    let client = feed::client(Duration::from_secs(5));
    let mut get = client
        .get(url.as_str())
        .header("User-Agent", "Resona")
        .header("Accept", "text/plain")
        .header("Cache-Control", "no-store");
    if daily {
        get = get.header("X-Resona-Daily", "1");
    }
    let reply = get.call().ok()?;
    if reply.status() != 200 {
        return None;
    }
    let mut text = String::new();
    reply
        .into_body()
        .into_reader()
        .take(65)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= 64).then_some(text)
}

pub(super) fn check(
    cache: &Cache,
    origin: Option<&str>,
    get: impl FnOnce(&Url, bool) -> Option<String>,
    github: &mut dyn feed::Feed,
) -> Option<Version> {
    if let Some(url) = origin.and_then(endpoint) {
        let day = jiff::Timestamp::now()
            .to_zoned(jiff::tz::TimeZone::UTC)
            .date();
        let daily = cache.needs_daily_check(day).unwrap_or(false);
        if let Some(text) = get(&url, daily)
            && let Some(version) = release::version(text.trim())
        {
            if daily {
                let _ = cache.record_daily_check(day);
            }
            return Some(version);
        }
    }
    // No origin configured, outage or malformed response. No daily value is
    // ever passed to the GitHub client.
    cache.latest(github, &Job::new(10)).ok().map(|r| r.version)
}
