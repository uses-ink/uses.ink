//! What crosses between the store and the object.

use edge_api::{Claimed, Claiming, Released};
use edge_object_nonce::{Ask, Verdict};
use serde::{Deserialize, Serialize};

use super::Misread;

/// What the object is asked to do with the pair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// Remember it.
    #[default]
    Claim,
    /// Forget it.
    Release,
}

/// A claim or the release of one, as the object receives it. Both sides of a deploy read it
/// loosely (decision 0372): a body with no `act` is a claim, and a field this version does not
/// know is ignored, so a Worker and an object of different versions understand each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wire {
    /// What to do. Always written; a body from before the field has none and is a claim.
    #[serde(default)]
    pub act: Act,
    /// The key's 16 bytes.
    pub key: [u8; 16],
    /// The nonce's 16 bytes.
    pub nonce: [u8; 16],
    /// When the claim ends.
    pub until: u64,
    /// When it is made.
    pub now: u64,
    /// How many nonces one key may hold.
    pub most: usize,
}

impl Wire {
    /// The release of the pair of `claiming`.
    pub fn releasing(claiming: Claiming) -> Self {
        Self { act: Act::Release, ..Self::from(claiming) }
    }
}

impl From<Claiming> for Wire {
    fn from(claiming: Claiming) -> Self {
        Self {
            act: Act::Claim,
            key: *claiming.key.bytes(),
            nonce: *claiming.nonce.bytes(),
            until: claiming.until,
            now: claiming.now,
            most: claiming.most,
        }
    }
}

impl From<Wire> for Ask {
    fn from(wire: Wire) -> Self {
        Self { key: wire.key, nonce: wire.nonce, until: wire.until, now: wire.now, most: wire.most }
    }
}

/// What the object tells of a [`Wire`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// What a claim found.
    Claimed(Answer),
    /// The pair is forgotten, or was not remembered.
    Released,
}

impl Told {
    /// What an object said: the answer of this version, or the bare [`Answer`] an object from
    /// before releases said to every body, which is a claim's.
    pub fn read(body: &[u8]) -> Result<Self, Misread> {
        match serde_json::from_slice::<Self>(body) {
            Ok(told) => Ok(told),
            Err(source) => serde_json::from_slice::<Answer>(body).map(Self::Claimed).map_err(|_| Misread { source }),
        }
    }

    /// What a claim came to, or none when the object answered with a release.
    pub const fn claimed(self) -> Option<Claimed> {
        match self {
            Self::Claimed(answer) => Some(answer.into_claimed()),
            Self::Released => None,
        }
    }

    /// What a release came to. An object from before releases takes the body for a claim and
    /// says so: the pair is then remembered, which is [`Released::Kept`] until its window ends.
    pub const fn released(self) -> Released {
        match self {
            Self::Released => Released::Done,
            Self::Claimed(_) => Released::Kept,
        }
    }
}

/// What a claim found, as the object answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// New: remembered.
    Fresh,
    /// Seen before.
    Replay,
    /// The key is at its bound.
    Full,
    /// The object is new and the request older than its quiet period.
    Quiet {
        /// Seconds until the quiet period ends.
        seconds: u64,
    },
}

impl From<Verdict> for Answer {
    fn from(verdict: Verdict) -> Self {
        match verdict {
            Verdict::Fresh => Self::Fresh,
            Verdict::Replay => Self::Replay,
            Verdict::Full => Self::Full,
            Verdict::Quiet { seconds } => Self::Quiet { seconds },
        }
    }
}

impl Answer {
    /// The claim's result, in the API's words.
    const fn into_claimed(self) -> Claimed {
        match self {
            Self::Fresh => Claimed::Fresh,
            Self::Replay => Claimed::Replay,
            Self::Full => Claimed::Full,
            Self::Quiet { seconds } => Claimed::Quiet { seconds },
        }
    }
}

impl From<Answer> for Claimed {
    fn from(answer: Answer) -> Self {
        answer.into_claimed()
    }
}
