//! Which site the account layer talks to.
//!
//! Every call in this crate is written against Roblox (`*.roblox.com`). A
//! look-alike service that serves the same web API under its own domain can be
//! used instead: [`rewrite`] runs on each request that leaves through the
//! session agent (and the anonymous agent) and, when another platform is
//! selected, swaps the host, and the host in the `Origin` and `Referer`
//! headers. Nothing else in the crate needs to know.
//!
//! Selected with the Platform option in Studio Settings (restart required) or
//! `RUSTUDIO_PLATFORM`:
//!
//! * `roblox` (default): no rewriting.
//! * `rokori`: every `*.roblox.com` host becomes `www.rokori.com`. That is how
//!   rokori's own creator dashboard reaches the API (one host for all paths).
//! * `rokori-subdomains`: `apis.roblox.com` becomes `apis.rokori.com`, and so
//!   on, for a service that keeps Roblox's separate hosts.
//!
//! The sign-in cookie keeps the name `.ROBLOSECURITY` unless
//! `RUSTUDIO_PLATFORM_COOKIE` names another.
//!
//! The session cookie is only ever attached by callers that already checked
//! the original `roblox.com` URL; this rewrite happens after that, so a
//! request is never sent anywhere but the platform the person selected.

use std::sync::atomic::{AtomicU8, Ordering};

use ureq::http::{HeaderValue, Request, Response, Uri};
use ureq::middleware::MiddlewareNext;
use ureq::{Body, Error, SendBody};

/// The domain a rewritten host ends in.
const OTHER_DOMAIN: &str = "rokori.com";
/// The one host of `rokori` mode.
const GATEWAY_HOST: &str = "www.rokori.com";
const ROBLOX_DOMAIN: &str = "roblox.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Roblox,
    /// All calls to one host.
    Rokori,
    /// Each Roblox host to the same-named host of the other domain.
    RokoriSubdomains,
}

impl Platform {
    pub fn parse(s: &str) -> Option<Platform> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "roblox" => Some(Platform::Roblox),
            "rokori" | "rokori-gateway" => Some(Platform::Rokori),
            "rokori-subdomains" | "rokori-sub" => Some(Platform::RokoriSubdomains),
            _ => None,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Selects the platform for all later requests.
pub fn set(p: Platform) {
    CURRENT.store(p as u8, Ordering::Relaxed);
}

pub fn current() -> Platform {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Platform::Rokori,
        2 => Platform::RokoriSubdomains,
        _ => Platform::Roblox,
    }
}

/// Selects the platform named by `RUSTUDIO_PLATFORM`, if it is set and valid.
pub fn set_from_env() {
    if let Some(p) = std::env::var("RUSTUDIO_PLATFORM").ok().as_deref().and_then(Platform::parse) {
        set(p);
    }
}

fn is_roblox_host(host: &str) -> bool {
    host == ROBLOX_DOMAIN || host.ends_with(".roblox.com")
}

/// Whether `host` belongs to the selected non-Roblox platform (so the
/// rotated session cookie it answers with can be trusted).
pub fn is_platform_host(host: &str) -> bool {
    current() != Platform::Roblox && (host == OTHER_DOMAIN || host.ends_with(".rokori.com"))
}

/// The host a Roblox host is served from on the selected platform.
pub fn map_host(host: &str) -> Option<String> {
    if !is_roblox_host(host) {
        return None;
    }
    match current() {
        Platform::Roblox => None,
        Platform::Rokori => Some(GATEWAY_HOST.to_owned()),
        Platform::RokoriSubdomains => {
            let prefix = &host[..host.len() - ROBLOX_DOMAIN.len()];
            Some(format!("{prefix}{OTHER_DOMAIN}"))
        }
    }
}

fn map_uri(uri: &Uri) -> Option<Uri> {
    let new_host = map_host(uri.host()?)?;
    let authority = match uri.port_u16() {
        Some(port) => format!("{new_host}:{port}"),
        None => new_host,
    };
    let path_and_query = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
    Uri::builder()
        .scheme(uri.scheme()?.clone())
        .authority(authority.as_str())
        .path_and_query(path_and_query)
        .build()
        .ok()
}

/// `https://create.roblox.com/x` -> `https://www.rokori.com/x` (an `Origin` or
/// `Referer` value).
fn map_origin(value: &str) -> Option<String> {
    let (scheme, rest) = value.split_once("://")?;
    let host_end = rest.find(['/', ':', '?', '#']).unwrap_or(rest.len());
    let new_host = map_host(&rest[..host_end])?;
    Some(format!("{scheme}://{new_host}{}", &rest[host_end..]))
}

static COOKIE_NAME: std::sync::RwLock<Option<Option<String>>> = std::sync::RwLock::new(None);

fn cookie_name_file() -> std::path::PathBuf {
    crate::session::cookie_file().with_file_name("platform-cookie-name")
}

fn clean_cookie_name(n: &str) -> Option<String> {
    let n = n.trim().trim_end_matches('=').to_owned();
    (!n.is_empty() && n != ".ROBLOSECURITY").then_some(n)
}

/// The sign-in cookie's name on the selected platform when it isn't
/// `.ROBLOSECURITY`: `RUSTUDIO_PLATFORM_COOKIE`, else the name remembered
/// from the last pasted `NAME=VALUE` (see [`remember_cookie_name`]).
fn cookie_name() -> Option<String> {
    if let Some(v) = COOKIE_NAME.read().ok().and_then(|g| g.clone()) {
        return v;
    }
    let v = std::env::var("RUSTUDIO_PLATFORM_COOKIE")
        .ok()
        .and_then(|n| clean_cookie_name(&n))
        .or_else(|| {
            std::fs::read_to_string(cookie_name_file())
                .ok()
                .and_then(|n| clean_cookie_name(&n))
        });
    if let Ok(mut g) = COOKIE_NAME.write() {
        *g = Some(v.clone());
    }
    v
}

/// Remembers the name of the session cookie a user pasted as `NAME=VALUE`
/// (Rokori may not call it `.ROBLOSECURITY`), so requests carry it under
/// that name. The value itself is stored as usual.
pub fn remember_cookie_name(name: &str) {
    let v = clean_cookie_name(name);
    match &v {
        Some(n) => {
            let f = cookie_name_file();
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(f, n);
        }
        None => {
            let _ = std::fs::remove_file(cookie_name_file());
        }
    }
    if let Ok(mut g) = COOKIE_NAME.write() {
        *g = Some(v);
    }
}

/// The `ureq` middleware: points a request at the selected platform.
pub fn rewrite(mut req: Request<SendBody<'_>>, next: MiddlewareNext<'_>) -> Result<Response<Body>, Error> {
    if current() != Platform::Roblox {
        if let Some(uri) = map_uri(req.uri()) {
            *req.uri_mut() = uri;
        }
        for name in ["origin", "referer"] {
            let mapped = req
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(map_origin)
                .and_then(|v| HeaderValue::from_str(&v).ok());
            if let Some(v) = mapped {
                req.headers_mut().insert(name, v);
            }
        }
        if let Some(name) = cookie_name() {
            let renamed = req
                .headers()
                .get("cookie")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix(".ROBLOSECURITY="))
                .and_then(|rest| HeaderValue::from_str(&format!("{name}={rest}")).ok());
            if let Some(v) = renamed {
                req.headers_mut().insert("cookie", v);
            }
        }
    }
    next.handle(req)
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test: the selection is process-wide, so the cases run in sequence.
    #[test]
    fn maps_hosts_and_urls() {
        set(Platform::Roblox);
        assert_eq!(map_host("apis.roblox.com"), None);

        set(Platform::Rokori);
        assert_eq!(map_host("develop.roblox.com").as_deref(), Some("www.rokori.com"));
        assert_eq!(map_host("rbxcdn.com"), None);
        assert_eq!(map_host("evilroblox.com"), None);
        let uri: Uri = "https://apis.roblox.com/universes/v1/search?a=1".parse().unwrap();
        assert_eq!(map_uri(&uri).unwrap().to_string(), "https://www.rokori.com/universes/v1/search?a=1");
        assert_eq!(map_origin("https://www.roblox.com/").as_deref(), Some("https://www.rokori.com/"));
        assert!(is_platform_host("www.rokori.com"));
        assert!(!is_platform_host("evilrokori.com"));

        set(Platform::RokoriSubdomains);
        assert_eq!(map_host("apis.roblox.com").as_deref(), Some("apis.rokori.com"));
        assert_eq!(map_host("roblox.com").as_deref(), Some("rokori.com"));

        assert_eq!(Platform::parse("Rokori-Sub"), Some(Platform::RokoriSubdomains));
        assert_eq!(Platform::parse("nope"), None);
        set(Platform::Roblox);
    }
}
