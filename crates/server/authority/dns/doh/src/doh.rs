//! The resolver.

use authority_dns::{Host, Resolver};

use crate::{Answer, Asker, Reply, Undone};

/// A [`Resolver`] that asks a DNS-over-HTTPS server through an [`Asker`].
#[derive(Debug)]
pub struct Doh<A> {
    asker: A,
    server: String,
}

impl<A: Asker> Doh<A> {
    /// The media type of the JSON form.
    const ACCEPT: &'static str = "application/dns-json";

    /// The response code of a name that does not exist.
    const NXDOMAIN: u16 = 3;

    /// A resolver over `asker`, asking `server`: the URL of its `/dns-query` endpoint.
    pub fn new(asker: A, server: impl Into<String>) -> Self {
        Self { asker, server: server.into() }
    }

    /// The URL of the question for `host`. A host is a checked name, so it needs no escaping.
    fn question(&self, host: &Host) -> String {
        let joint = if self.server.contains('?') { '&' } else { '?' };
        format!("{}{joint}name={}&type=TXT", self.server, host.as_str())
    }
}

impl<A: Asker> Resolver for Doh<A> {
    type Error = Undone<A::Error>;

    async fn txt(&self, host: &Host) -> Result<Vec<String>, Self::Error> {
        let body = self.asker.get(&self.question(host), Self::ACCEPT).await.map_err(Undone::Asked)?;
        let reply: Reply = serde_json::from_str(&body).map_err(Undone::Unread)?;
        match reply.status {
            0 => Ok(reply.answer.iter().filter(|answer| answer.kind == Answer::TXT).map(Answer::text).collect()),
            Self::NXDOMAIN => Ok(Vec::new()),
            rcode => Err(Undone::Refused { rcode }),
        }
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::unwrap_used, reason = "tests stop at the first surprise")]

    use super::*;
    use crate::Fake;
    use control::DomainName;

    fn host() -> Host {
        Host::of(&"www.example.org".parse::<DomainName>().unwrap())
    }

    fn doh(fake: Fake) -> Doh<Fake> {
        Doh::new(fake, "https://dns.test/dns-query")
    }

    #[test]
    fn the_records_of_a_host_are_the_texts_of_its_txt_answers() {
        let fake = Fake::new();
        fake.answer(&host(), r#"{"Status":0,"Answer":[{"name":"x","type":5,"data":"y."},{"name":"x","type":16,"data":"\"uses-ink-domain=abc\""}]}"#);
        let found = pollster::block_on(doh(fake).txt(&host())).unwrap();
        assert_eq!(found, ["uses-ink-domain=abc"]);
    }

    #[test]
    fn the_pieces_of_a_long_record_are_joined() {
        let fake = Fake::new();
        fake.answer(&host(), r#"{"Status":0,"Answer":[{"type":16,"data":"\"uses-ink-do\"\"main=abc\""}]}"#);
        assert_eq!(pollster::block_on(doh(fake).txt(&host())).unwrap(), ["uses-ink-domain=abc"]);
    }

    #[test]
    fn an_escaped_quote_is_a_quote_of_the_text() {
        let fake = Fake::new();
        fake.answer(&host(), r#"{"Status":0,"Answer":[{"type":16,"data":"\"a\\\"b\""}]}"#);
        assert_eq!(pollster::block_on(doh(fake).txt(&host())).unwrap(), ["a\"b"]);
    }

    #[test]
    fn a_name_with_no_record_and_a_name_that_does_not_exist_are_empty_lists() {
        let fake = Fake::new();
        fake.answer(&host(), r#"{"Status":0}"#);
        assert_eq!(pollster::block_on(doh(fake).txt(&host())).unwrap(), Vec::<String>::new());
        let gone = Fake::new();
        gone.answer(&host(), r#"{"Status":3,"Answer":[]}"#);
        assert_eq!(pollster::block_on(doh(gone).txt(&host())).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_failing_server_is_an_error_with_its_code() {
        let fake = Fake::new();
        fake.answer(&host(), r#"{"Status":2}"#);
        let error = pollster::block_on(doh(fake).txt(&host())).unwrap_err();
        assert!(matches!(error, Undone::Refused { rcode: 2 }), "{error}");
    }

    #[test]
    fn what_is_not_json_and_what_is_not_answered_are_errors_with_causes() {
        let fake = Fake::new();
        fake.answer(&host(), "<html>");
        let error = pollster::block_on(doh(fake).txt(&host())).unwrap_err();
        assert!(matches!(error, Undone::Unread(_)), "{error}");
        assert!(std::error::Error::source(&error).is_some());
        let down = Fake::new();
        let error = pollster::block_on(doh(down).txt(&host())).unwrap_err();
        assert!(matches!(error, Undone::Asked(_)), "{error}");
    }

    #[test]
    fn the_question_names_the_host_and_the_type() {
        let fake = Fake::new();
        fake.answer(&host(), r#"{"Status":0}"#);
        let resolver = doh(fake);
        pollster::block_on(resolver.txt(&host())).unwrap();
        assert_eq!(resolver.asker.asked(), ["https://dns.test/dns-query?name=_uses-ink.www.example.org&type=TXT"]);
    }
}
