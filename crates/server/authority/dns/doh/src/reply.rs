//! What a DNS-over-HTTPS server answers, in the JSON form.

use serde::Deserialize;

/// The answer to a question: a response code and the records that answer it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct Reply {
    /// The DNS response code: 0 is no error, 3 is a name that does not exist.
    pub status: u16,
    /// The records of the answer. A name with no record of the type has none.
    #[serde(default)]
    pub answer: Vec<Answer>,
}

/// One record of an answer.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Answer {
    /// The record type: 16 is TXT, and a CNAME on the way to one is 5.
    #[serde(rename = "type")]
    pub kind: u16,
    /// The data as the server wrote it: for a TXT, its character strings in double quotes.
    #[serde(default)]
    pub data: String,
}

impl Answer {
    /// The record type of TXT.
    pub const TXT: u16 = 16;

    /// The text of a TXT record: the character strings between its quotes, joined. A string a
    /// server wrote without quotes is taken whole.
    pub fn text(&self) -> String {
        let mut text = String::new();
        let mut quoted = false;
        let mut escaped = false;
        let mut seen = false;
        for letter in self.data.chars() {
            match (quoted, escaped, letter) {
                (true, true, letter) => {
                    text.push(letter);
                    escaped = false;
                }
                (true, false, '\\') => escaped = true,
                (true, false, '"') => quoted = false,
                (true, false, letter) => text.push(letter),
                (false, _, '"') => {
                    quoted = true;
                    seen = true;
                }
                (false, _, _) => {}
            }
        }
        if seen { text } else { self.data.clone() }
    }
}
