//! Personal data removed from a snapshot before it is written (ADR-0030 §4).
//!
//! Conception (français) : un instantané peut être confié à quelqu'un d'autre (ou à un
//! agent) pour analyse. Avant l'écriture, chaque texte du JSON (valeurs **et** clés) est
//! nettoyé : le dossier personnel devient `~`, le nom d'utilisateur `<utilisateur>`, une
//! adresse électronique `<adresse>`. Le nettoyage porte sur le JSON final, pas sur des
//! champs choisis : un chemin glissé dans une propriété, un message d'erreur ou un
//! paramètre est couvert aussi. Le nombre de remplacements est noté dans l'instantané
//! (`privacy.replacements`) : l'analyse sait qu'un nom d'objet a pu changer.

use serde_json::Value as Json;

/// Placeholder of the user name.
pub const USER_PLACEHOLDER: &str = "<utilisateur>";
/// Placeholder of an e-mail address.
pub const EMAIL_PLACEHOLDER: &str = "<adresse>";

/// What to remove: the home folder and the user name of this session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Privacy {
    /// Home folder (`/home/alice`, `C:\Users\alice`), replaced by `~`.
    pub home: Option<String>,
    /// User name (`alice`), replaced by [`USER_PLACEHOLDER`] where it stands as a word.
    pub user: Option<String>,
}

impl Privacy {
    /// Home folder and user name of the running session (`HOME` / `USERPROFILE`,
    /// `USER` / `USERNAME`, else the last component of the home folder).
    pub fn from_env() -> Privacy {
        let var = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let home = var("HOME").or_else(|| var("USERPROFILE"));
        let user = var("USER").or_else(|| var("USERNAME")).or_else(|| {
            home.as_deref()
                .and_then(|h| h.rsplit(['/', '\\']).find(|c| !c.is_empty()))
                .map(String::from)
        });
        Privacy { home, user }
    }

    /// `text` without the home folder, the user name nor e-mail addresses, and the
    /// number of replacements.
    pub fn scrub(&self, text: &str) -> (String, usize) {
        let mut n = 0;
        let mut out = text.to_string();
        if let Some(home) = self
            .home
            .as_deref()
            .map(|h| h.trim_end_matches(['/', '\\']))
            .filter(|h| h.len() > 1)
        {
            let count = out.matches(home).count();
            if count > 0 {
                out = out.replace(home, "~");
                n += count;
            }
        }
        // Adresses avant le nom : « alice.martin@exemple.fr » part en entier.
        let (s, c) = replace_emails(&out);
        out = s;
        n += c;
        if let Some(user) = self.user.as_deref().filter(|u| u.chars().count() >= 3) {
            let (s, c) = replace_word(&out, user, USER_PLACEHOLDER);
            out = s;
            n += c;
        }
        (out, n)
    }

    /// Scrubs every string of `value` (keys included); returns the number of
    /// replacements.
    pub fn scrub_json(&self, value: &mut Json) -> usize {
        match value {
            Json::String(s) => {
                let (t, n) = self.scrub(s);
                if n > 0 {
                    *s = t;
                }
                n
            }
            Json::Array(a) => a.iter_mut().map(|v| self.scrub_json(v)).sum(),
            Json::Object(m) => {
                let mut n = 0;
                let old = std::mem::take(m);
                for (k, mut v) in old {
                    let (k2, nk) = self.scrub(&k);
                    n += nk + self.scrub_json(&mut v);
                    m.insert(k2, v);
                }
                n
            }
            _ => 0,
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Replaces `word` (ASCII case-insensitive) where it is not part of a longer word.
fn replace_word(text: &str, word: &str, by: &str) -> (String, usize) {
    let lower = text.to_lowercase();
    let w = word.to_lowercase();
    // `to_lowercase` can change byte lengths outside ASCII: compare on ASCII only.
    if lower.len() != text.len() || w.len() != word.len() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut n = 0;
    let mut i = 0;
    while let Some(pos) = lower[i..].find(&w) {
        let start = i + pos;
        let end = start + w.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        out.push_str(&text[i..start]);
        if before.is_none_or(|c| !is_word_char(c)) && after.is_none_or(|c| !is_word_char(c)) {
            out.push_str(by);
            n += 1;
        } else {
            out.push_str(&text[start..end]);
        }
        i = end;
    }
    out.push_str(&text[i..]);
    (out, n)
}

fn is_local_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "._%+-".contains(c)
}

fn is_domain_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '.' || c == '-'
}

/// Replaces `local@domain.tld` addresses by [`EMAIL_PLACEHOLDER`].
fn replace_emails(text: &str) -> (String, usize) {
    if !text.contains('@') {
        return (text.to_string(), 0);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut n = 0;
    let mut i = 0;
    let mut copied = 0;
    while i < chars.len() {
        if chars[i] == '@' {
            let mut s = i;
            while s > copied && is_local_char(chars[s - 1]) {
                s -= 1;
            }
            let mut e = i + 1;
            while e < chars.len() && is_domain_char(chars[e]) {
                e += 1;
            }
            // Pas de point final dans le domaine (« écrire à a@b.fr. »).
            while e > i + 1 && chars[e - 1] == '.' {
                e -= 1;
            }
            let domain: String = chars[i + 1..e].iter().collect();
            let dot = domain.find('.');
            if s < i && dot.is_some_and(|d| d > 0 && d + 1 < domain.len()) {
                out.extend(&chars[copied..s]);
                out.push_str(EMAIL_PLACEHOLDER);
                n += 1;
                copied = e;
                i = e;
                continue;
            }
        }
        i += 1;
    }
    out.extend(&chars[copied..]);
    (out, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alice() -> Privacy {
        Privacy {
            home: Some("/home/alice".into()),
            user: Some("alice".into()),
        }
    }

    #[test]
    fn home_user_and_addresses_are_removed() {
        let p = alice();
        let (s, n) = p.scrub("/home/alice/Projets/piece.gustave");
        assert_eq!(s, "~/Projets/piece.gustave");
        assert_eq!(n, 1);
        let (s, _) = p.scrub("Alice a écrit à alice.martin@exemple.fr.");
        assert_eq!(s, "<utilisateur> a écrit à <adresse>.");
        // Mot plus long : intact.
        assert_eq!(p.scrub("Malicette").0, "Malicette");
        assert_eq!(p.scrub("x@y").0, "x@y");
    }

    #[test]
    fn json_keys_and_values_are_scrubbed() {
        let p = alice();
        let mut v = serde_json::json!({"/home/alice/a": ["alice", 3, {"k": "b@c.org"}]});
        assert_eq!(p.scrub_json(&mut v), 3);
        assert_eq!(
            v,
            serde_json::json!({"~/a": ["<utilisateur>", 3, {"k": "<adresse>"}]})
        );
    }
}
