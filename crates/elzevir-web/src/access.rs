// SPDX-License-Identifier: GPL-3.0-or-later
//! Listener/Host boundaries and source-IP restrictions, independent of authentication.

use axum::{
    Router,
    extract::{ConnectInfo, Request, State},
    http::{HeaderValue, StatusCode, header, uri::Authority},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Redirect, Response},
};
use std::net::{IpAddr, SocketAddr};

/// Validated request policy for one HTTP listener.
#[derive(Clone, Default)]
pub struct AccessPolicy(Policy, Option<(SocketAddr, SocketAddr)>);

#[derive(Clone, Default)]
enum Policy {
    #[default]
    Shared,
    Hosts {
        catalog: String,
        staff: String,
    },
    Catalog,
    Staff(Vec<Network>),
    /// The staff enters only here or by the protected listener.
    StaffHereOnly,
}

/// Invalid access configuration, without echoing values.
#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error("invalid staff access configuration")]
pub struct AccessError;

impl AccessPolicy {
    /// Restricts catalog and staff routes to distinct DNS hostnames.
    ///
    /// # Errors
    /// Refuses invalid, duplicate or non-ASCII DNS names.
    pub fn hostnames(catalog: &str, staff: &str) -> Result<Self, AccessError> {
        let catalog = normalize_hostname(catalog)?;
        let staff = normalize_hostname(staff)?;
        if catalog == staff {
            return Err(AccessError);
        }
        Ok(Self(Policy::Hosts { catalog, staff }, None))
    }

    /// Catalog listener with no staff handlers reachable.
    #[must_use]
    pub const fn catalog_only() -> Self {
        Self(Policy::Catalog, None)
    }

    /// The main listener beside a protected one: from this computer everything opens, and
    /// from any other a staff page leads to the protected address
    /// (docs/specs/operations/access-addresses.md, §8, items 2 and 3).
    #[must_use]
    pub const fn staff_here_only() -> Self {
        Self(Policy::StaffHereOnly, None)
    }

    /// Staff listener, optionally restricted to TCP peer IPs/CIDRs.
    ///
    /// # Errors
    /// Refuses invalid networks or more than thirty-two entries.
    pub fn staff_only(networks: &[String]) -> Result<Self, AccessError> {
        if networks.len() > 32 {
            return Err(AccessError);
        }
        let networks = networks
            .iter()
            .map(|s| Network::parse(s))
            .collect::<Result<_, _>>()?;
        Ok(Self(Policy::Staff(networks), None))
    }

    /// Enables navigation redirects after both actual listener addresses are known.
    #[must_use]
    pub fn with_listener_addresses(mut self, catalog: SocketAddr, staff: SocketAddr) -> Self {
        self.1 = if catalog.port() != 0 && staff.port() != 0 {
            Some((catalog, staff))
        } else {
            None
        };
        self
    }
}

/// Normalizes a DNS name without accepting URL components or wildcards.
///
/// # Errors
/// Refuses empty, oversized or invalid ASCII DNS labels.
pub fn normalize_hostname(value: &str) -> Result<String, AccessError> {
    let name = value.strip_suffix('.').unwrap_or(value);
    if name.is_empty() || name.len() > 253 || !name.is_ascii() || name.parse::<IpAddr>().is_ok() {
        return Err(AccessError);
    }
    for label in name.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(AccessError);
        }
    }
    Ok(name.to_ascii_lowercase())
}

/// One address, or a network of them.
#[derive(Clone)]
pub(crate) struct Network {
    address: IpAddr,
    prefix: u8,
}

impl Network {
    pub(crate) fn parse(value: &str) -> Result<Self, AccessError> {
        let (address, prefix) = value
            .split_once('/')
            .map_or((value, None), |(a, p)| (a, Some(p)));
        let address: IpAddr = address.parse().map_err(|_| AccessError)?;
        let bits = if address.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.map_or(Ok(bits), |p| p.parse::<u8>().map_err(|_| AccessError))?;
        if prefix > bits {
            return Err(AccessError);
        }
        Ok(Self { address, prefix })
    }

    /// Itself, unless it is so large that it takes in addresses of anyone.
    pub(crate) fn narrow(self) -> Result<Self, AccessError> {
        let least = if self.address.is_ipv4() { 8 } else { 7 };
        if self.prefix < least {
            return Err(AccessError);
        }
        Ok(self)
    }

    pub(crate) fn contains(&self, address: IpAddr) -> bool {
        match (self.address, address) {
            (IpAddr::V4(network), address) => {
                let address = match address {
                    IpAddr::V4(a) => Some(a),
                    IpAddr::V6(a) => a.to_ipv4_mapped(),
                };
                address.is_some_and(|a| {
                    self.prefix == 0
                        || (u32::from(network) ^ u32::from(a)) >> (32 - self.prefix) == 0
                })
            }
            (IpAddr::V6(network), IpAddr::V6(address)) => {
                self.prefix == 0
                    || (u128::from(network) ^ u128::from(address)) >> (128 - self.prefix) == 0
            }
            _ => false,
        }
    }
}

fn authority(value: &str) -> Result<(String, Option<u16>), AccessError> {
    if value.len() > 260 || value.contains('@') || value.ends_with(':') {
        return Err(AccessError);
    }
    let authority: Authority = value.parse().map_err(|_| AccessError)?;
    if value.contains(':') && authority.port_u16().is_none_or(|port| port == 0) {
        return Err(AccessError);
    }
    Ok((normalize_hostname(authority.host())?, authority.port_u16()))
}

fn request_host(request: &Request) -> Result<String, AccessError> {
    let mut hosts = request.headers().get_all(header::HOST).iter();
    let host = hosts
        .next()
        .and_then(|h| h.to_str().ok())
        .ok_or(AccessError)?;
    if hosts.next().is_some() {
        return Err(AccessError);
    }
    let (host, port) = authority(host)?;
    if let Some(uri_authority) = request.uri().authority() {
        let (uri_host, uri_port) = authority(uri_authority.as_str())?;
        if request.uri().scheme_str() != Some("http")
            || uri_host != host
            || uri_port.unwrap_or(80) != port.unwrap_or(80)
        {
            return Err(AccessError);
        }
    }
    Ok(host)
}

async fn enforce(State(policy): State<AccessPolicy>, mut request: Request, next: Next) -> Response {
    // Only the server's own encrypted listener may state it, further inside.
    request.headers_mut().remove(ENCRYPTED);
    let encrypted_before = crate::proxies::passed(&request).is_some_and(|passed| passed.https);
    let path = request.uri().path();
    let staff = path == "/equipe" || path.starts_with("/equipe/");
    let asset = path.starts_with("/static/");
    match &policy.0 {
        Policy::Hosts {
            catalog,
            staff: staff_host,
        } => {
            let Ok(host) = request_host(&request) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            let allowed = if host == *catalog {
                !staff
            } else if host == *staff_host {
                staff || asset
            } else {
                false
            };
            if !allowed {
                if let Some((catalog_address, staff_address)) = policy.1
                    && request.method() == axum::http::Method::GET
                {
                    if host == *catalog && path == "/equipe" {
                        return redirect(&request, staff_host, staff_address.port());
                    }
                    if host == *staff_host && !staff && !asset {
                        return redirect(&request, catalog, catalog_address.port());
                    }
                }
                return StatusCode::NOT_FOUND.into_response();
            }
        }
        Policy::Catalog if staff => {
            if path == "/equipe"
                && request.method() == axum::http::Method::GET
                && let Some((_, address)) = policy.1
            {
                return same_host_redirect(&request, address);
            }
            return StatusCode::NOT_FOUND.into_response();
        }
        Policy::Staff(networks) => {
            if !staff && !asset {
                if request.method() == axum::http::Method::GET
                    && let Some((address, _)) = policy.1
                {
                    return same_host_redirect(&request, address);
                }
                return StatusCode::NOT_FOUND.into_response();
            }
            if !networks.is_empty() {
                let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
                if !peer.is_some_and(|peer| {
                    networks.iter().any(|network| network.contains(peer.0.ip()))
                }) {
                    return StatusCode::FORBIDDEN.into_response();
                }
            }
        }
        Policy::StaffHereOnly if staff && !encrypted_before && !from_here(&request) => {
            let read = [axum::http::Method::GET, axum::http::Method::HEAD];
            return match policy.1 {
                Some((_, address)) if read.contains(request.method()) => {
                    to_protected(&request, address)
                }
                _ => StatusCode::NOT_FOUND.into_response(),
            };
        }
        Policy::Shared | Policy::Catalog | Policy::StaffHereOnly => {}
    }
    if encrypted_before {
        return protected(request, next).await;
    }
    next.run(request).await
}

/// Whether a program of this computer asks, for itself and not for a visitor it brings.
fn from_here(request: &Request) -> bool {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
    peer.is_some_and(|peer| peer.0.ip().to_canonical().is_loopback())
        && !crate::opac_closed::passed_on(request.headers())
}

/// The same page at the protected address.
fn to_protected(request: &Request, address: SocketAddr) -> Response {
    let mut answer = same_host_redirect(request, address);
    let place = answer
        .headers()
        .get(header::LOCATION)
        .and_then(|place| place.to_str().ok())
        .and_then(|place| HeaderValue::from_str(&format!("https:{place}")).ok());
    if let Some(place) = place {
        answer.headers_mut().insert(header::LOCATION, place);
    }
    answer
}

fn redirect(request: &Request, host: &str, port: u16) -> Response {
    let path = request
        .uri()
        .path_and_query()
        .map_or("/", axum::http::uri::PathAndQuery::as_str);
    // The visitor of a server in front knows its port and not this one's.
    let port = match crate::proxies::passed(request) {
        Some(_) => String::new(),
        None => format!(":{port}"),
    };
    Redirect::temporary(&format!("//{host}{port}{path}")).into_response()
}

fn same_host_redirect(request: &Request, address: SocketAddr) -> Response {
    if !address.ip().is_unspecified() {
        let host = match address.ip() {
            IpAddr::V4(ip) => ip.to_string(),
            IpAddr::V6(ip) => format!("[{ip}]"),
        };
        return redirect(request, &host, address.port());
    }
    let mut hosts = request.headers().get_all(header::HOST).iter();
    let authority = hosts
        .next()
        .and_then(|h| h.to_str().ok())
        .filter(|s| s.len() <= 260 && !s.contains('@'))
        .and_then(|s| s.parse::<Authority>().ok());
    let Some(authority) = authority.filter(|_| hosts.next().is_none()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let host = authority.host();
    if authority.as_str().strip_prefix(host).is_none_or(|suffix| {
        !suffix.is_empty() && authority.port_u16().is_none_or(|port| port == 0)
    }) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let ip = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
        .parse::<IpAddr>();
    if ip.is_err() && normalize_hostname(host).is_err() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    redirect(request, host, address.port())
}

/// Marks, inside the server only, a request that arrived through its own HTTPS.
const ENCRYPTED: header::HeaderName = header::HeaderName::from_static("x-elzevir-encrypted");

/// Whether this request arrived through the server's own HTTPS.
pub(crate) fn encrypted(headers: &header::HeaderMap) -> bool {
    headers.contains_key(ENCRYPTED)
}

/// Prepares the application for the server's own HTTPS listener: only the published `names`
/// answer, cookies never travel without encryption and the server writes `https` links.
/// [`restrict_access`] goes around it (docs/specs/operations/publishing.md, §1, item 7).
pub fn encrypted_access(router: Router, names: &[String]) -> Router {
    router.layer(from_fn_with_state(names.to_vec(), published))
}

/// Prepares the application for the protected address of the library's network, which
/// answers by whatever name or number leads there. [`restrict_access`] goes around it
/// (docs/specs/operations/access-addresses.md, §8, item 4).
pub fn encrypted_network(router: Router) -> Router {
    router.layer(axum::middleware::from_fn(protected))
}

async fn published(State(names): State<Vec<String>>, request: Request, next: Next) -> Response {
    if !request_host(&request).is_ok_and(|host| names.contains(&host)) {
        return StatusCode::MISDIRECTED_REQUEST.into_response();
    }
    protected(request, next).await
}

async fn protected(mut request: Request, next: Next) -> Response {
    request
        .headers_mut()
        .insert(ENCRYPTED, HeaderValue::from_static("1"));
    let mut response = next.run(request).await;
    if let header::Entry::Occupied(mut cookies) = response.headers_mut().entry(header::SET_COOKIE) {
        for cookie in cookies.iter_mut() {
            let secure = cookie.to_str().ok().and_then(|text| {
                let marked = text
                    .split(';')
                    .any(|part| part.trim().eq_ignore_ascii_case("secure"));
                (!marked).then(|| HeaderValue::from_str(&format!("{text}; Secure")).ok())?
            });
            if let Some(secure) = secure {
                *cookie = secure;
            }
        }
    }
    response
}

/// Applies listener boundaries and security headers before route handlers.
pub fn restrict_access(router: Router, policy: AccessPolicy) -> Router {
    router
        .layer(from_fn_with_state(policy, enforce))
        .layer(axum::middleware::map_response(crate::security::headers))
}
