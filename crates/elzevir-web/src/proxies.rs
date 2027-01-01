// SPDX-License-Identifier: GPL-3.0-or-later
//! A server of the library in front of this one, which says who each visitor is
//! (docs/specs/operations/access-addresses.md, §9).

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::{
    Router,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, HeaderValue, header},
    middleware::{Next, from_fn_with_state},
    response::Response,
};

use crate::access::{AccessError, Network};

/// The most servers and networks a library names.
const MOST: usize = 32;

/// The servers whose word about the visitor is believed; none, until the library names them.
#[derive(Clone, Default)]
pub struct TrustedProxies(Arc<[Network]>);

impl TrustedProxies {
    /// Reads the addresses and networks of the servers.
    ///
    /// # Errors
    /// Refuses more than thirty-two, one that is not an address, and a network so large that
    /// it takes in anyone.
    pub fn new(servers: &[String]) -> Result<Self, AccessError> {
        if servers.len() > MOST {
            return Err(AccessError);
        }
        servers
            .iter()
            .map(|server| Network::parse(server).and_then(Network::narrow))
            .collect::<Result<Vec<_>, _>>()
            .map(|servers| Self(servers.into()))
    }

    fn has(&self, address: IpAddr) -> bool {
        self.0.iter().any(|server| server.contains(address))
    }

    /// The visitor: the last address of `X-Forwarded-For` that is not one of these servers.
    /// What comes before it, the visitor may have written. `None` when it cannot be told.
    fn visitor(&self, headers: &HeaderMap) -> Option<IpAddr> {
        let mut first = None;
        for said in headers.get_all(FORWARDED_FOR).iter().rev() {
            for one in said.to_str().ok()?.rsplit(',') {
                let address = one.trim().parse::<IpAddr>().ok()?.to_canonical();
                if !self.has(address) {
                    return Some(address);
                }
                first = Some(address);
            }
        }
        // The visit began at one of the servers themselves.
        first
    }
}

const FORWARDED_FOR: &str = "x-forwarded-for";
const REAL_IP: &str = "x-real-ip";

/// A visit that a trusted server passed on, and whether the visitor reached it by HTTPS.
#[derive(Clone, Copy)]
pub(crate) struct Passed {
    pub(crate) https: bool,
}

/// Whether the visitor reached a trusted server by HTTPS; `None` for a direct visit.
pub(crate) fn passed(request: &Request) -> Option<Passed> {
    request.extensions().get::<Passed>().copied()
}

/// Gives the application the address of the visitor and not that of the servers in front.
/// It goes around [`crate::restrict_access`].
pub fn behind(router: Router, servers: TrustedProxies) -> Router {
    if servers.0.is_empty() {
        return router;
    }
    router.layer(from_fn_with_state(servers, name_the_visitor))
}

async fn name_the_visitor(
    State(servers): State<TrustedProxies>,
    mut request: Request,
    next: Next,
) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|peer| peer.0.ip().to_canonical());
    let Some(peer) = peer.filter(|peer| servers.has(*peer)) else {
        return next.run(request).await;
    };
    let headers = request.headers();
    let known = servers.visitor(headers);
    let https = headers
        .get_all("x-forwarded-proto")
        .iter()
        .next_back()
        .and_then(|said| said.to_str().ok()?.rsplit(',').next())
        .is_some_and(|said| said.trim().eq_ignore_ascii_case("https"));
    match known {
        Some(visitor) => {
            let headers = request.headers_mut();
            // The address is now the visitor's own, so nothing is left to say about who
            // passed the visit on (docs/specs/opac/restricted-pages.md, item 8).
            headers.remove(FORWARDED_FOR);
            headers.remove(REAL_IP);
            headers.remove(header::FORWARDED);
            headers.remove(header::VIA);
            request
                .extensions_mut()
                .insert(ConnectInfo(SocketAddr::new(visitor, 0)));
            request.extensions_mut().insert(Passed { https });
        }
        // A browser on this computer, which passes by no server.
        None if peer.is_loopback() && !crate::opac_closed::passed_on(headers) => {}
        // Whoever it is did not come from inside just because the server is there.
        None => {
            let unknown = HeaderValue::from_static("unknown");
            request.headers_mut().insert(REAL_IP, unknown);
        }
    }
    next.run(request).await
}
