//! Outbound HTTP defaults shared by web fetch and the add-ons. Each connection uses one DNS answer set, and each answer has a limit.

use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use reqwest::{Client, ClientBuilder, Response, Url, redirect::Policy};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Address,
    Unavailable,
}

/// Neither a proxy nor a redirect may choose a different destination.
pub fn client(timeout: Duration) -> ClientBuilder {
    Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .retry(reqwest::retry::never())
        .timeout(timeout)
}

/// Resolve once and pin all answers to the original host for TLS and the HTTP Host header.
/// Refuse the entire set when any address is outside the public address space.
pub async fn pinned(url: &Url, timeout: Duration) -> Result<Client, Error> {
    let port = url.port_or_known_default().ok_or(Error::Address)?;
    let builder = client(timeout);
    let builder = if let Some(domain) = url.domain() {
        let absolute = format!("{}.", domain.trim_end_matches('.'));
        let addresses: Vec<_> = tokio::net::lookup_host((absolute.as_str(), port))
            .await
            .map_err(|_| Error::Unavailable)?
            .collect();
        if !vetted(&addresses) {
            return Err(Error::Address);
        }
        builder.resolve_to_addrs(domain, &addresses)
    } else {
        // reqwest dials IP literals directly. The brackets identify an IPv6 host.
        url.host_str()
            .and_then(|host| host.trim_matches(['[', ']']).parse().ok())
            .filter(|ip| public(*ip))
            .ok_or(Error::Address)?;
        builder
    };
    builder.build().map_err(|_| Error::Unavailable)
}

/// Why an answer was not read to its end.
#[derive(Debug, PartialEq, Eq)]
pub enum BodyError {
    TooLarge,
    Unavailable,
}

/// Reads an answer of at most `max_bytes`. A larger one is refused before it is read, when it says how large it is.
pub async fn read_body(mut response: Response, max_bytes: usize) -> Result<Vec<u8>, BodyError> {
    if response
        .content_length()
        .is_some_and(|size| size > max_bytes as u64)
    {
        return Err(BodyError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| BodyError::Unavailable)? {
        if chunk.len() > max_bytes - body.len() {
            return Err(BodyError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn vetted(addresses: &[SocketAddr]) -> bool {
    !addresses.is_empty() && addresses.iter().all(|a| public(a.ip()))
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, d] = ip.octets();
            !matches!(a, 0 | 10 | 127 | 224..=255)
                && !matches!(
                    (a, b),
                    (100, 64..=127) | (169, 254) | (172, 16..=31) | (192, 168) | (198, 18..=19)
                )
                && !matches!((a, b, c), (192, 0, 0 | 2) | (192, 88, 99) | (198, 51, 100) | (203, 0, 113))
                // Azure's host virtual IP sits outside the ordinary metadata link-local range.
                && (a, b, c, d) != (168, 63, 129, 16)
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..0x4000).contains(&a)
                && !matches!(a, 0x2002 | 0x3fff)
                && !(a == 0x2001 && (b <= 0x1ff || b == 0xdb8))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_mixed_dns_and_special_addresses() {
        let public = "1.1.1.1:443".parse::<SocketAddr>().ok();
        assert!(public.is_some());
        let answers: Vec<_> = public.into_iter().collect();
        assert!(vetted(&answers));
        assert!(!vetted(&[]));
        for address in [
            "127.0.0.1:443",
            "10.0.0.1:443",
            "169.254.169.254:443",
            "168.63.129.16:443",
            "100.100.100.200:443",
            "192.168.10.3:443",
            "[::1]:443",
            "[::ffff:127.0.0.1]:443",
            "[fd00:ec2::254]:443",
            "[2002:7f00:1::]:443",
            "[3fff:1::1]:443",
            "192.88.99.2:443",
        ] {
            let mut mixed = answers.clone();
            mixed.extend(address.parse::<SocketAddr>().ok());
            assert_eq!(mixed.len(), 2, "{address}");
            assert!(!vetted(&mixed), "{address}");
        }
    }
}
