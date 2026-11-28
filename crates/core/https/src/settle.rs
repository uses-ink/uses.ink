//! Where a git url really leads: its redirects, followed here and judged, so the connection
//! git makes goes to the place the policy allows and to no other.

use reqwest::blocking::Client;
use reqwest::header::LOCATION;
use reqwest::redirect::Policy;
use url::Url;

use crate::{Barred, Follow, Https, Misconfigured, Reach};

impl Https {
    /// The request git makes first, and the path it ends with: what a redirect must keep.
    const TAIL: &'static str = "/info/refs?service=git-upload-pack";
    /// The most redirects of one request that are followed.
    const HOPS: usize = 8;

    /// The url git is to connect to for `written`, after the redirects of its first request are
    /// followed here (unless [`Follow::Never`]) and each is judged by [`Https::reach`]: the same
    /// host or an allowed one, https, the same request, and no address on this server's own network
    /// unless that is allowed. A url with no redirect is returned as written. The probe carries no
    /// credential. A probe that gets no answer is not a refusal: the connection git makes reports
    /// what is wrong, and it follows no redirect of its own ([`Https::options`]).
    ///
    /// Blocking.
    ///
    /// # Errors
    ///
    /// [`Barred`] when the url, or a place a redirect leads, is refused.
    pub fn settle(&self, written: &str) -> Result<String, Barred> {
        let mut url = Url::parse(written).map_err(|source| Barred::Url { written: written.to_owned(), source })?;
        if url.scheme() != "https" {
            return Err(Barred::Scheme { url: written.to_owned() });
        }
        let origin = Reach::host_of(&url)?.to_string();
        self.reach.admit(&Reach::host_of(&url)?)?;
        if self.follow == Follow::Never {
            return Ok(written.to_owned());
        }
        let Ok(client) = self.probe() else { return Ok(written.to_owned()) };
        let mut base = written.trim_end_matches('/').to_owned();
        for hop in 0..Self::HOPS {
            let Some(next) = Self::redirect(&client, &base)? else {
                return Ok(if hop == 0 { written.to_owned() } else { base });
            };
            url = next;
            let host = Reach::host_of(&url)?;
            if url.scheme() != "https" {
                return Err(Barred::Scheme { url: url.to_string() });
            }
            if !self.reach.leads(&origin, &host.to_string()) {
                return Err(Barred::Host { host: host.to_string(), origin });
            }
            self.reach.admit(&host)?;
            let Some(kept) = url.as_str().strip_suffix(Self::TAIL) else {
                return Err(Barred::Tail { url: url.to_string() });
            };
            kept.clone_into(&mut base);
        }
        Err(Barred::Hops { limit: Self::HOPS })
    }

    /// The client of the probe: the settings of the connection, and no redirect followed.
    fn probe(&self) -> Result<Client, Misconfigured> {
        Client::builder()
            .tls_backend_preconfigured(self.client()?)
            .https_only(true)
            .http1_only()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(self.connect)
            .timeout(self.total)
            .dns_resolver(self.reach.resolver())
            .build()
            .map_err(Misconfigured::Client)
    }

    /// Where the first request for `base` is redirected to, as the address of the request, or
    /// nothing when it is answered, or not answered at all.
    fn redirect(client: &Client, base: &str) -> Result<Option<Url>, Barred> {
        let asked = format!("{base}{}", Self::TAIL);
        let Ok(answer) = client.get(&asked).send() else { return Ok(None) };
        if !answer.status().is_redirection() {
            return Ok(None);
        }
        let Some(location) = answer.headers().get(LOCATION).and_then(|value| value.to_str().ok()) else {
            return Ok(None);
        };
        let from = Url::parse(&asked).map_err(|source| Barred::Url { written: asked.clone(), source })?;
        from.join(location).map(Some).map_err(|source| Barred::Url { written: location.to_owned(), source })
    }
}
