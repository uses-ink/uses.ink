//! The approval page's two steps over the API's own approve routes (decision 0262), called as the
//! browser that asked: the same session, the same origin check, the same gate on codes that name
//! nothing, the same step-up, and the same fingerprint comparison as `ink`'s own approvals.

use clock::{Clock as _, System};
use control::{AccountKind, Id};
use edge_api::{Answers, Method, Status};
use jiff::Timestamp;
use serde::Deserialize;
use web::view::{Decided, Pending, Reach, Settled};
use web::{Failure, UserCode, Verdict};

use crate::selfhost::dash::browser::Browser;
use crate::selfhost::dash::said::Said;

/// What `GET /v1/approve/<code>` shows an approver.
#[derive(Debug, Deserialize)]
struct Asking {
    fingerprint: String,
    label: String,
    kind: String,
    site: Option<String>,
    rights: Vec<String>,
    lifetime: String,
    asked: Timestamp,
}

/// What `POST /v1/approve/<code>` answers: the key approved.
#[derive(Debug, Deserialize)]
struct Approved {
    fingerprint: String,
    expires: Timestamp,
}

impl<A: Answers> Browser<'_, A> {
    /// The request `code` names, as the page that asks a person to decide.
    pub(super) async fn approval_of(&self, who: Id<AccountKind>, code: &UserCode) -> Result<Pending, Failure> {
        let seen: Asking = self.json(&format!("/v1/approve/{code}")).await?;
        let reach = Reach { kind: seen.kind, site: seen.site, rights: seen.rights, lifetime: seen.lifetime };
        let orgs = self.pages.control.orgs_of(who).await?;
        let orgs = orgs.into_iter().map(|standing| (standing.org.id, standing.org.name.clone())).collect();
        Ok(Pending::new(code.clone(), (seen.label, seen.fingerprint), reach, (seen.asked, System.now()))
            .with_orgs(orgs))
    }

    /// Approves or turns down the request `code` names, and the page that says which.
    pub(super) async fn approval_given(&self, code: &UserCode, verdict: &Verdict) -> Result<Settled, Failure> {
        let path = format!("/v1/approve/{code}");
        let decided = match verdict {
            Verdict::Allow(_) | Verdict::Give(..) => {
                let (fingerprint, org) = match verdict {
                    Verdict::Give(fingerprint, org) => (fingerprint, Some(org.to_string())),
                    Verdict::Allow(fingerprint) => (fingerprint, None),
                    Verdict::Deny => return Err(Failure::Missing { field: web::Field::Fingerprint }),
                };
                let body =
                    serde_json::json!({ "fingerprint": fingerprint.as_str(), "org": org }).to_string().into_bytes();
                let reply = self.call(Method::Post, &path, body).await;
                if reply.status != Status::Ok {
                    return Err(Said::failure(&reply));
                }
                let approved: Approved = serde_json::from_slice(&reply.body).map_err(|source| Said::unread(&source))?;
                Decided::Approved { fingerprint: approved.fingerprint, expires: Some(approved.expires) }
            }
            Verdict::Deny => {
                let reply = self.call(Method::Delete, &path, Vec::new()).await;
                if reply.status != Status::Ok {
                    return Err(Said::failure(&reply));
                }
                Decided::Denied
            }
        };
        Ok(Settled::new(decided, System.now()))
    }
}
