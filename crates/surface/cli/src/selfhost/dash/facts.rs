//! What the dashboard learns about each build from where the self-host records it (decision 0260):
//! the commit, the branch, the time and the reason from the build's stored log, the page count and
//! the pages that changed from the manifests of the deploy and the one before it. Nothing is
//! guessed: a build with no stored log has no origin, and a deploy with nothing before it has no
//! change.

use std::collections::{BTreeMap, HashMap};

use edge_api::Answers;
use model::{DeployId, Hash, Manifest, MediaType};
use web::Failure;
use web::view::Change;

use crate::selfhost::dash::browser::{Browser, Ledger};
use crate::selfhost::dash::replay::Replay;

/// The HTML pages one deploy serves, by route, with the hash of each page's bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pages(BTreeMap<String, Hash>);

impl Pages {
    /// The route of the not-found page, which is no page of the site.
    const GONE: &'static str = "/404";

    /// The pages `manifest` serves.
    pub(crate) fn of(manifest: &Manifest) -> Self {
        Self(
            manifest
                .entries()
                .iter()
                .filter(|entry| entry.media() == MediaType::Html && entry.route().as_str() != Self::GONE)
                .map(|entry| (entry.route().as_str().to_owned(), entry.blob()))
                .collect(),
        )
    }

    /// How many pages.
    pub(crate) fn count(&self) -> u64 {
        u64::try_from(self.0.len()).unwrap_or(u64::MAX)
    }

    /// What these pages changed against `before`.
    pub(crate) fn change(&self, before: &Self) -> Change {
        let routes = |filter: &dyn Fn(&String, &Hash) -> bool| -> Vec<String> {
            self.0.iter().filter(|(route, blob)| filter(route, blob)).map(|(route, _)| route.clone()).collect()
        };
        Change {
            added: routes(&|route, _| !before.0.contains_key(route)),
            edited: routes(&|route, blob| before.0.get(route).is_some_and(|was| was != blob)),
            removed: before.0.keys().filter(|route| !self.0.contains_key(*route)).cloned().collect(),
        }
    }
}

impl<A: Answers> Browser<'_, A> {
    /// Fills the facts of the first `shown` builds of `ledger`: from each one's stored log, and
    /// from the manifests of its deploy and of the deploy before it.
    pub(super) async fn learn(&self, site: &control::Site, ledger: &mut Ledger, shown: usize) -> Result<(), Failure> {
        let mut held: HashMap<DeployId, Pages> = HashMap::new();
        for at in 0..ledger.attempts.len().min(shown) {
            let Some(job) = ledger.jobs.get(at) else { break };
            let replay = self.replay(site, job).await?;
            let mut facts = replay.as_ref().map_or_default(Replay::facts);
            let made = ledger.attempts.get(at).and_then(|attempt| attempt.deploy.as_ref()).map(|deploy| deploy.id);
            if let Some(id) = made {
                let pages = self.pages(site, id, &mut held).await?;
                facts = facts.paged(pages.count());
                let before = ledger.deploys.iter().skip_while(|deploy| deploy.id != id).nth(1).map(|deploy| deploy.id);
                if let Some(before) = before {
                    let then = self.pages(site, before, &mut held).await?;
                    facts = facts.changed(pages.change(&then));
                }
            }
            if let Some(attempt) = ledger.attempts.get_mut(at) {
                attempt.facts = facts;
            }
        }
        Ok(())
    }

    /// The pages of `deploy`, read once.
    async fn pages(
        &self,
        site: &control::Site,
        deploy: DeployId,
        held: &mut HashMap<DeployId, Pages>,
    ) -> Result<Pages, Failure> {
        if let Some(found) = held.get(&deploy) {
            return Ok(found.clone());
        }
        let read = Pages::of(&self.pages.control.manifest(site.id, deploy).await?);
        held.insert(deploy, read.clone());
        Ok(read)
    }
}

#[cfg(test)]
mod test {
    use model::{Route, Served};

    use super::*;

    fn manifest(pages: &[(&str, &[u8])]) -> Manifest {
        let entries = pages
            .iter()
            .map(|(route, bytes)| Served::new(Route::parse(*route).unwrap(), Hash::of(bytes), MediaType::Html, vec![]))
            .collect();
        Manifest::new(entries).unwrap()
    }

    #[test]
    fn a_deploy_counts_its_pages_and_not_the_not_found_page() {
        let pages = Pages::of(&manifest(&[("/", b"home"), ("/about/", b"about"), ("/404", b"gone")]));
        assert_eq!(pages.count(), 2);
    }

    #[test]
    fn a_change_lists_the_pages_added_edited_and_removed() {
        let before = Pages::of(&manifest(&[("/", b"home"), ("/about/", b"about"), ("/old/", b"old")]));
        let after = Pages::of(&manifest(&[("/", b"home"), ("/about/", b"about, longer"), ("/posts/new/", b"new")]));
        let change = after.change(&before);
        assert_eq!(change.added, ["/posts/new/"]);
        assert_eq!(change.edited, ["/about/"]);
        assert_eq!(change.removed, ["/old/"]);
        assert!(after.change(&after).is_empty());
    }
}
