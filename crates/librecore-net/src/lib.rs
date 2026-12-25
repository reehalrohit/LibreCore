// SPDX-License-Identifier: GPL-3.0-only
//! Experimental URL parsing, origin policy, cookie scoping, and storage isolation for LibreCore.
//!
//! No network I/O or TLS implementation is included yet; TLS and certificate validation will be
//! integrated only after a documented dependency, security, and licence review.

use std::collections::HashMap;

/// Parsed URL representation covering the core special schemes (`http`, `https`, `file`, `data`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Url {
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

/// Security origin model per the HTML same-origin policy.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Origin {
    Tuple {
        scheme: String,
        host: String,
        port: Option<u16>,
    },
    Opaque,
}

impl Origin {
    #[must_use]
    pub fn is_same_origin(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (
                Self::Tuple {
                    scheme: s1,
                    host: h1,
                    port: p1,
                },
                Self::Tuple {
                    scheme: s2,
                    host: h2,
                    port: p2,
                },
            ) if s1 == s2 && h1 == h2 && p1 == p2
        )
    }

    #[must_use]
    pub fn is_secure_context(&self) -> bool {
        match self {
            Self::Tuple { scheme, host, .. } => {
                scheme == "https" || host == "localhost" || host == "127.0.0.1" || host == "[::1]"
            }
            Self::Opaque => false,
        }
    }
}

/// Errors returned when parsing URLs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UrlError {
    MissingScheme,
    InvalidScheme,
    MissingHost,
    InvalidPort,
    UserInfoForbidden,
}

impl Url {
    /// Parses an absolute URL string into normalized components.
    ///
    /// Rejects embedded credentials (`user:pass@host`) to avoid authority-confusion bugs.
    pub fn parse(input: &str) -> Result<Self, UrlError> {
        let trimmed = input.trim();
        let (scheme_raw, rest) = trimmed.split_once(':').ok_or(UrlError::MissingScheme)?;
        let scheme = scheme_raw.to_ascii_lowercase();
        if scheme.is_empty()
            || !scheme
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic())
            || !scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            return Err(UrlError::InvalidScheme);
        }

        let (rest, fragment) = match rest.split_once('#') {
            Some((before, frag)) => (before, Some(frag.to_owned())),
            None => (rest, None),
        };
        let (rest, query) = match rest.split_once('?') {
            Some((before, q)) => (before, Some(q.to_owned())),
            None => (rest, None),
        };

        if let Some(after_slashes) = rest.strip_prefix("//") {
            let (authority, raw_path) = match after_slashes.find('/') {
                Some(pos) => (&after_slashes[..pos], &after_slashes[pos..]),
                None => (after_slashes, "/"),
            };
            if authority.contains('@') {
                return Err(UrlError::UserInfoForbidden);
            }
            let (host, port) = parse_authority(authority, &scheme)?;
            if host.is_empty() && scheme != "file" {
                return Err(UrlError::MissingHost);
            }
            return Ok(Self {
                scheme,
                host,
                port,
                path: normalize_path(raw_path),
                query,
                fragment,
            });
        }

        Ok(Self {
            scheme,
            host: String::new(),
            port: None,
            path: rest.to_owned(),
            query,
            fragment,
        })
    }

    /// Computes the security `Origin` for this URL.
    #[must_use]
    pub fn origin(&self) -> Origin {
        if matches!(self.scheme.as_str(), "http" | "https" | "ws" | "wss") {
            Origin::Tuple {
                scheme: self.scheme.clone(),
                host: self.host.clone(),
                port: self.port.or_else(|| default_port(&self.scheme)),
            }
        } else {
            Origin::Opaque
        }
    }

    /// Returns the effective port (explicit or scheme default).
    #[must_use]
    pub fn effective_port(&self) -> Option<u16> {
        self.port.or_else(|| default_port(&self.scheme))
    }
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        _ => None,
    }
}

fn parse_authority(authority: &str, scheme: &str) -> Result<(String, Option<u16>), UrlError> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let end = after_open.find(']').ok_or(UrlError::MissingHost)?;
        let host = format!("[{}]", after_open[..end].to_ascii_lowercase());
        let remainder = &after_open[end + 1..];
        let port = if remainder.is_empty() {
            None
        } else if let Some(port_str) = remainder.strip_prefix(':') {
            parse_port(port_str, scheme)?
        } else {
            return Err(UrlError::InvalidPort);
        };
        return Ok((host, port));
    }

    if let Some((host, port_str)) = authority.rsplit_once(':') {
        let port = parse_port(port_str, scheme)?;
        Ok((host.to_ascii_lowercase(), port))
    } else {
        Ok((authority.to_ascii_lowercase(), None))
    }
}

fn parse_port(port_str: &str, scheme: &str) -> Result<Option<u16>, UrlError> {
    if port_str.is_empty() {
        return Ok(None);
    }
    let parsed = port_str.parse::<u16>().map_err(|_| UrlError::InvalidPort)?;
    if parsed == 0 {
        return Err(UrlError::InvalidPort);
    }
    if default_port(scheme) == Some(parsed) {
        Ok(None)
    } else {
        Ok(Some(parsed))
    }
}

fn normalize_path(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", segments.join("/"))
    }
}

/// Origin-isolated key/value storage (foundation for `localStorage`/`sessionStorage`).
#[derive(Clone, Debug, Default)]
pub struct OriginStorage {
    buckets: HashMap<Origin, HashMap<String, String>>,
}

impl OriginStorage {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a key in the given origin's partition. Opaque origins are rejected.
    pub fn set(
        &mut self,
        origin: &Origin,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> bool {
        if matches!(origin, Origin::Opaque) {
            return false;
        }
        self.buckets
            .entry(origin.clone())
            .or_default()
            .insert(key.into(), value.into());
        true
    }

    /// Reads a key strictly from the given origin's partition.
    #[must_use]
    pub fn get(&self, origin: &Origin, key: &str) -> Option<&str> {
        if matches!(origin, Origin::Opaque) {
            return None;
        }
        self.buckets.get(origin)?.get(key).map(String::as_str)
    }

    /// Removes a key strictly from the given origin's partition.
    pub fn remove(&mut self, origin: &Origin, key: &str) -> Option<String> {
        if matches!(origin, Origin::Opaque) {
            return None;
        }
        self.buckets.get_mut(origin)?.remove(key)
    }
}

/// A scoped cookie entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub host: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
}

/// In-memory cookie jar enforcing host, path, `Secure`, and `HttpOnly` scoping.
#[derive(Clone, Debug, Default)]
pub struct CookieJar {
    cookies: Vec<Cookie>,
}

impl CookieJar {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores a cookie strictly for its host/path/security attributes.
    pub fn insert(&mut self, cookie: Cookie) {
        if let Some(existing) = self
            .cookies
            .iter_mut()
            .find(|c| c.host == cookie.host && c.path == cookie.path && c.name == cookie.name)
        {
            *existing = cookie;
        } else {
            self.cookies.push(cookie);
        }
    }

    /// Returns cookies matching `url`. When `for_script` is true, `HttpOnly` cookies are hidden.
    #[must_use]
    pub fn matching(&self, url: &Url, for_script: bool) -> Vec<&Cookie> {
        let is_secure = url.scheme == "https" || url.scheme == "wss";
        self.cookies
            .iter()
            .filter(|c| {
                c.host == url.host
                    && url.path.starts_with(&c.path)
                    && (!c.secure || is_secure)
                    && (!for_script || !c.http_only)
            })
            .collect()
    }
}

/// HTTP request descriptor for future networking integration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Request {
    pub method: String,
    pub url: Url,
    pub headers: Vec<(String, String)>,
}

/// HTTP response descriptor for future networking integration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls_normalizes_paths_and_computes_origins() {
        let a = Url::parse("HTTPS://Example.COM:443/a/b/../c?x=1#top").unwrap();
        let b = Url::parse("https://example.com/a/c").unwrap();
        let c = Url::parse("http://example.com/a/c").unwrap();

        assert_eq!(a.scheme, "https");
        assert_eq!(a.host, "example.com");
        assert_eq!(a.port, None);
        assert_eq!(a.effective_port(), Some(443));
        assert_eq!(a.path, "/a/c");
        assert_eq!(a.query.as_deref(), Some("x=1"));
        assert_eq!(a.fragment.as_deref(), Some("top"));
        assert!(a.origin().is_same_origin(&b.origin()));
        assert!(!a.origin().is_same_origin(&c.origin()));
        assert!(a.origin().is_secure_context());
        assert!(!c.origin().is_secure_context());
        assert_eq!(
            Url::parse("https://user:pass@example.com/"),
            Err(UrlError::UserInfoForbidden)
        );
        assert_eq!(
            Url::parse("data:text/plain,hi").unwrap().origin(),
            Origin::Opaque
        );
    }

    #[test]
    fn enforces_origin_storage_and_cookie_isolation() {
        let origin_a = Url::parse("https://a.example/").unwrap().origin();
        let origin_b = Url::parse("https://b.example/").unwrap().origin();
        let mut storage = OriginStorage::new();
        assert!(storage.set(&origin_a, "token", "secret-a"));
        assert!(!storage.set(&Origin::Opaque, "token", "nope"));
        assert_eq!(storage.get(&origin_a, "token"), Some("secret-a"));
        assert_eq!(storage.get(&origin_b, "token"), None);

        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "sid".to_owned(),
            value: "123".to_owned(),
            host: "a.example".to_owned(),
            path: "/app".to_owned(),
            secure: true,
            http_only: true,
        });
        let https_app = Url::parse("https://a.example/app/home").unwrap();
        let http_app = Url::parse("http://a.example/app/home").unwrap();
        let other = Url::parse("https://b.example/app/home").unwrap();

        assert_eq!(jar.matching(&https_app, false).len(), 1);
        assert!(jar.matching(&https_app, true).is_empty());
        assert!(jar.matching(&http_app, false).is_empty());
        assert!(jar.matching(&other, false).is_empty());
    }
}
