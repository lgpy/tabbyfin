//! Simkl (simkl.com), where the user's watches can be kept beyond their server: its Jellyfin
//! plugin sends them there, and here their list is read back for [`crate::history`], with what
//! has been deleted since. It's only read; nothing of the user's is sent.
//!
//! The rules it sets its clients (api.simkl.org/api-rules): one request after another, the whole
//! list once and only what changed after, and only when its activity times moved.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use tabbyfin_core::credentials::Credentials;
use tokio::sync::Mutex;

use crate::history::{self, Deed, Record, Title};

/// Tabbyfin's id at Simkl (simkl.com/settings/developer). It's public, not a secret. A build can
/// have another, or an empty one to go without Simkl.
pub const CLIENT_ID: &str = match option_env!("TABBYFIN_SIMKL_CLIENT_ID") {
    Some(id) => id,
    None => "ee1ce9d93bd87ffeb1c7424880c13675b65d232382f12cfb307beeb7dfdefff2",
};
const API: &str = "https://api.simkl.com";
/// How many titles to ask the details of in one go, and how long between two.
const DETAILS_AT_ONCE: usize = 40;
const BETWEEN: Duration = Duration::from_millis(250);

/// One at a time: a second refresh of the token would cut the first's off.
static TALKING: Mutex<()> = Mutex::const_new(());

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Simkl couldn't be reached: {0}")]
    Http(#[from] reqwest::Error),
    /// Not connected, or the user ended it at Simkl.
    #[error("not signed in to Simkl")]
    SignedOut,
    /// The code wasn't approved in time.
    #[error("the Simkl code ran out")]
    Expired,
    #[error("Simkl answered {0}")]
    Refused(String),
}

type Result<T> = std::result::Result<T, Error>;

/// What the user opens to let Tabbyfin read their list.
#[derive(Debug, Clone, Deserialize)]
pub struct Code {
    device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    expires_in: u64,
    interval: Option<u64>,
}

impl Code {
    /// The page to approve it on, with the code filled in.
    pub fn url(&self) -> &str {
        self.verification_uri_complete
            .as_deref()
            .unwrap_or(&self.verification_uri)
    }
}

#[derive(Debug, Deserialize)]
struct Granted {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
}

#[derive(Debug, Deserialize)]
struct Refusal {
    error: String,
}

/// The tokens as they're kept, in the credential store.
#[derive(serde::Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    /// In seconds since 1970.
    until: u64,
}

impl From<Granted> for Tokens {
    fn from(granted: Granted) -> Self {
        Self {
            access: granted.access_token,
            refresh: granted.refresh_token,
            until: history::now() + granted.expires_in,
        }
    }
}

/// One account's connection to Simkl.
#[derive(Clone)]
pub struct Simkl {
    http: reqwest::Client,
    api: String,
    client_id: String,
    account: String,
    credentials: Credentials,
}

impl Simkl {
    /// `None` in a build without a client id.
    pub fn new(account: &str, credentials: Credentials) -> Option<Self> {
        (!CLIENT_ID.is_empty()).then(|| Self::at(API, CLIENT_ID, account, credentials))
    }

    fn at(api: &str, client_id: &str, account: &str, credentials: Credentials) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .user_agent(concat!("tabbyfin/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default();
        Self {
            http,
            api: api.to_owned(),
            client_id: client_id.to_owned(),
            account: account.to_owned(),
            credentials,
        }
    }

    fn key(&self) -> String {
        format!("simkl/{}", self.account)
    }

    /// The store answers on its own thread, so waiting for it is off this one.
    async fn stored<T: Send + 'static>(
        &self,
        ask: impl FnOnce(Credentials, String) -> T + Send + 'static,
    ) -> Option<T> {
        let (credentials, key) = (self.credentials.clone(), self.key());
        tokio::task::spawn_blocking(move || ask(credentials, key)).await.ok()
    }

    async fn tokens(&self) -> Option<Tokens> {
        let text = self.stored(|credentials, key| credentials.load(&key)).await??;
        serde_json::from_str(&text).ok()
    }

    async fn keep(&self, tokens: &Tokens) -> Result<()> {
        let text = serde_json::to_string(tokens).map_err(|err| Error::Refused(err.to_string()))?;
        match self
            .stored(move |credentials, key| credentials.store(&key, &text))
            .await
        {
            Some(Ok(())) => Ok(()),
            _ => Err(Error::Refused("the sign-in couldn't be kept".into())),
        }
    }

    pub async fn connected(&self) -> bool {
        self.tokens().await.is_some()
    }

    /// Starts connecting: the user approves the code, and [`Self::approved`] waits for it.
    pub async fn connect(&self) -> Result<Code> {
        let form = [("client_id", self.client_id.as_str()), ("scope", "media:read")];
        let response = self
            .http
            .post(format!("{}/oauth2/device", self.api))
            .form(&form)
            .send()
            .await?;
        Ok(response.error_for_status()?.json().await?)
    }

    /// Waits until the user approved `code`, and keeps the sign-in.
    pub async fn approved(&self, code: &Code) -> Result<()> {
        let end = tokio::time::Instant::now() + Duration::from_secs(code.expires_in);
        let mut every = Duration::from_secs(code.interval.unwrap_or(5));
        loop {
            tokio::time::sleep(every).await;
            if tokio::time::Instant::now() >= end {
                return Err(Error::Expired);
            }
            let form = [
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", &self.client_id),
                ("device_code", &code.device_code),
            ];
            match self.token(&form).await {
                Ok(tokens) => return self.keep(&tokens).await,
                Err(Error::Refused(error)) if error == "authorization_pending" => {}
                Err(Error::Refused(error)) if error == "slow_down" => every += Duration::from_secs(5),
                Err(Error::Refused(error)) if error == "expired_token" => return Err(Error::Expired),
                // The phone was in the browser: a request can break off with the app put away.
                Err(Error::Http(err)) => tracing::info!("asking Simkl again: {err}"),
                Err(err) => return Err(err),
            }
        }
    }

    async fn token(&self, form: &[(&str, &str)]) -> Result<Tokens> {
        let response = self
            .http
            .post(format!("{}/oauth2/token", self.api))
            .form(form)
            .send()
            .await?;
        if response.status().is_success() {
            return Ok(response.json::<Granted>().await?.into());
        }
        let status = response.status();
        Err(Error::Refused(
            response
                .json::<Refusal>()
                .await
                .map_or_else(|_| status.to_string(), |refusal| refusal.error),
        ))
    }

    /// Ends the connection here and at Simkl, and forgets its list.
    pub async fn disconnect(&self) {
        let _one = TALKING.lock().await;
        let tokens = self.tokens().await;
        self.stored(|credentials, key| credentials.delete(&key)).await;
        history::change(&self.account, |record| {
            record.simkl.clear();
            record.simkl_as_of.clear();
        })
        .await;
        if let Some(tokens) = tokens {
            let form = [
                ("client_id", self.client_id.as_str()),
                ("token", tokens.refresh.as_str()),
            ];
            if let Err(err) = self
                .http
                .post(format!("{}/oauth2/revoke", self.api))
                .form(&form)
                .send()
                .await
            {
                tracing::info!("couldn't tell Simkl of the disconnecting: {err}");
            }
        }
    }

    async fn renew(&self, old: &Tokens) -> Result<Tokens> {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", self.client_id.as_str()),
            ("refresh_token", old.refresh.as_str()),
        ];
        match self.token(&form).await {
            Ok(tokens) => {
                self.keep(&tokens).await?;
                Ok(tokens)
            }
            Err(Error::Refused(error)) if error == "invalid_grant" => {
                self.stored(|credentials, key| credentials.delete(&key)).await;
                Err(Error::SignedOut)
            }
            Err(err) => Err(err),
        }
    }

    async fn get(&self, tokens: &mut Option<Tokens>, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let app = [
            ("client_id", self.client_id.as_str()),
            ("app-name", "tabbyfin"),
            ("app-version", env!("CARGO_PKG_VERSION")),
        ];
        let mut renewed = false;
        loop {
            let mut request = self.http.get(format!("{}{path}", self.api)).query(&app).query(query);
            if let Some(tokens) = tokens.as_ref() {
                request = request.bearer_auth(&tokens.access);
            }
            let response = request.send().await?;
            match (response.status().as_u16(), tokens.as_ref()) {
                (401, Some(old)) if !renewed => {
                    let new = self.renew(old).await?;
                    *tokens = Some(new);
                    renewed = true;
                }
                (401, _) => return Err(Error::SignedOut),
                _ => return Ok(response.error_for_status()?.json().await?),
            }
        }
    }

    /// Brings the account's record up to date with the user's Simkl list.
    pub async fn sync(&self) -> Result<()> {
        let _one = TALKING.lock().await;
        let mut tokens = self.tokens().await.ok_or(Error::SignedOut)?;
        if tokens.until < history::now() + 86_400 {
            tokens = self.renew(&tokens).await?;
        }
        let mut tokens = Some(tokens);
        let record = history::load(&self.account).await;
        // Asked before the list: what changes while that loads is then told the next time.
        let times = times(&self.get(&mut tokens, "/sync/activities", &[]).await?);
        if times.get("all") != record.simkl_as_of.get("all") || times.is_empty() {
            let since = record.simkl_as_of.get("all").filter(|_| {
                // What was removed or rated isn't among the changes: then it's the whole list.
                times
                    .iter()
                    .filter(|(name, _)| name.ends_with("removed_from_list") || name.ends_with("rated_at"))
                    .all(|(name, time)| record.simkl_as_of.get(name) == Some(time))
            });
            let query: Vec<(&str, &str)> = since.iter().map(|since| ("date_from", since.as_str())).collect();
            let list = titles(&self.get(&mut tokens, "/sync/all-items", &query).await?);
            tracing::info!(titles = list.len(), whole = since.is_none(), "read the Simkl list");
            let whole = since.is_none();
            history::change(&self.account, |record| {
                take(record, list, whole);
                record.simkl_as_of = times;
            })
            .await;
        }
        Ok(())
    }

    /// Asks for what the listed titles are and lead to, the latest watched first. Some are asked
    /// for and kept at a time: a long list takes minutes, and the app may be closed.
    pub async fn detail(&self) {
        while self.detail_some().await {}
    }

    /// Whether there may be more to ask for.
    async fn detail_some(&self) -> bool {
        let _one = TALKING.lock().await;
        let record = history::load(&self.account).await;
        let mut wanted: Vec<&Title> = record
            .simkl
            .iter()
            .filter(|title| {
                // What a film leads to only Simkl knows; the rest the server tells of what it has.
                (!title.show && title.leads.is_none())
                    || (!title.detailed && !record.server.iter().any(|own| own.is(title.show, &title.ids)))
            })
            .collect();
        wanted.sort_by_key(|title| std::cmp::Reverse(title.deed.last));
        let mut more = wanted.len() > DETAILS_AT_ONCE;
        let mut found: BTreeMap<String, Title> = BTreeMap::new();
        for title in wanted.into_iter().take(DETAILS_AT_ONCE) {
            tokio::time::sleep(BETWEEN).await;
            // An id is `simkl:movies/123`: the kind is part of the address.
            let Some(path) = title.id.strip_prefix("simkl:") else {
                continue;
            };
            match self.get(&mut None, &format!("/{path}"), &[("extended", "full")]).await {
                Ok(details) => {
                    found.insert(title.id.clone(), detailed(title.clone(), &details));
                }
                Err(err) => {
                    tracing::info!("stopped asking Simkl for details: {err}");
                    more = false;
                    break;
                }
            }
        }
        if !found.is_empty() {
            history::change(&self.account, |record| {
                for title in &mut record.simkl {
                    if let Some(found) = found.remove(&title.id) {
                        let deed = title.deed;
                        *title = Title { deed, ..found };
                    }
                }
            })
            .await;
        }
        more
    }
}

/// The activity times, by `kind.what`, and the latest of all as `all`.
fn times(activities: &Value) -> BTreeMap<String, String> {
    let mut times = BTreeMap::new();
    for (name, value) in activities.as_object().into_iter().flatten() {
        match value {
            Value::String(time) => {
                times.insert(name.clone(), time.clone());
            }
            Value::Object(inner) => {
                for (what, time) in inner {
                    if let Value::String(time) = time {
                        times.insert(format!("{name}.{what}"), time.clone());
                    }
                }
            }
            _ => {}
        }
    }
    times
}

/// Puts `list` in the record: instead of all it had, or of just the same titles.
fn take(record: &mut Record, list: Vec<Title>, whole: bool) {
    let mut old: BTreeMap<String, Title> = std::mem::take(&mut record.simkl)
        .into_iter()
        .map(|title| (title.id.clone(), title))
        .collect();
    let mut all = Vec::new();
    for title in list {
        // What's been asked of it already stays.
        let known = old.remove(&title.id);
        all.push(match known {
            Some(known) if known.detailed => Title {
                deed: title.deed,
                ..known
            },
            _ => title,
        });
    }
    if !whole {
        all.extend(old.into_values());
    }
    // Put on the list to watch some day isn't watched.
    all.retain(|title| title.deed != Deed::default());
    record.simkl = all;
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The titles of a `/sync/all-items` answer. One that's only planned has an empty deed.
fn titles(list: &Value) -> Vec<Title> {
    ["movies", "shows", "anime"]
        .into_iter()
        .flat_map(|kind| {
            list[kind]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |entry| (kind, entry))
        })
        .filter_map(|(kind, entry)| {
            let stub = if entry["movie"].is_object() {
                &entry["movie"]
            } else {
                &entry["show"]
            };
            let ids: BTreeMap<String, String> = stub["ids"]
                .as_object()?
                .iter()
                .filter_map(|(name, id)| Some((name.clone(), text(id)?)))
                .collect();
            let simkl = ids.get("simkl")?;
            let show = kind != "movies" && entry["anime_type"].as_str() != Some("movie");
            let status = entry["status"].as_str().unwrap_or_default();
            let episodes = entry["watched_episodes_count"].as_u64().unwrap_or(0) as u32;
            let rating = entry["user_rating"].as_u64().map(|rating| rating.min(10) as u8);
            let deed = match status {
                "completed" | "watching" | "hold" | "dropped" | "notinteresting" => Deed {
                    finished: status == "completed",
                    plays: u32::from(status == "completed"),
                    episodes: if show { episodes } else { 0 },
                    dropped: matches!(status, "dropped" | "notinteresting"),
                    rating,
                    last: entry["last_watched_at"]
                        .as_str()
                        .and_then(jellyfin::time::parse_utc)
                        .and_then(|time| time.duration_since(std::time::SystemTime::UNIX_EPOCH).ok())
                        .map(|since| since.as_secs())
                        // Simkl's "a very long time ago".
                        .filter(|then| *then > 86_400),
                    ..Default::default()
                },
                _ => Deed::default(),
            };
            let path = match kind {
                "shows" => "tv",
                kind => kind,
            };
            Some(Title {
                id: format!("simkl:{path}/{simkl}"),
                show,
                name: text(&stub["title"])?,
                year: stub["year"].as_i64().map(|year| year as i32),
                ids: history::known_ids(&ids),
                deed,
                ..Default::default()
            })
        })
        .collect()
}

/// `title` with what its own page at Simkl says.
fn detailed(mut title: Title, details: &Value) -> Title {
    title.detailed = true;
    title.leads = Some(
        details["users_recommendations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|lead| lead["type"] == "movie")
            .filter_map(|lead| {
                let ids: BTreeMap<String, String> = lead["ids"]
                    .as_object()?
                    .iter()
                    .filter(|(name, _)| matches!(name.as_str(), "imdb" | "tmdb"))
                    .filter_map(|(name, id)| Some((name.clone(), text(id)?)))
                    .collect();
                (!ids.is_empty()).then_some(ids)
            })
            .collect(),
    );
    // An unknown one answers with an empty list.
    if !details.is_object() {
        return title;
    }
    // Anime goes by its English name, as servers have it.
    if let Some(name) = text(&details["en_title"]) {
        title.name = name;
    }
    title.genres = details["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(text)
        .collect();
    title.overview = text(&details["overview"]);
    title.language = text(&details["original_language"]);
    title.people = text(&details["director"])
        .iter()
        .flat_map(|names| names.split(','))
        .map(|name| (name.trim().to_owned(), "Director".to_owned()))
        .filter(|(name, _)| !name.is_empty())
        .collect();
    title
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use serde_json::json;
    use tabbyfin_core::CoreError;
    use tabbyfin_core::credentials::CredentialStore;
    use wiremock::matchers::{body_string_contains, header, method, path, query_param, query_param_is_missing};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::testing::ConfigDir;

    #[derive(Default)]
    struct Memory(std::sync::Mutex<HashMap<String, String>>);

    impl CredentialStore for Memory {
        fn load(&self, account: &str) -> Option<String> {
            self.0.lock().unwrap().get(account).cloned()
        }

        fn store(&self, account: &str, token: &str) -> std::result::Result<(), CoreError> {
            self.0.lock().unwrap().insert(account.into(), token.into());
            Ok(())
        }

        fn delete(&self, account: &str) {
            self.0.lock().unwrap().remove(account);
        }
    }

    fn list() -> Value {
        json!({
            "movies": [
                { "status": "completed", "last_watched_at": "2026-05-15T00:35:15Z", "user_rating": 9,
                  "movie": { "title": "Inception", "year": 2010, "ids": { "simkl": 472214, "imdb": "tt1375666", "tmdb": "27205" } } },
                { "status": "plantowatch", "last_watched_at": null, "user_rating": null,
                  "movie": { "title": "Later", "year": 2020, "ids": { "simkl": 5, "tmdb": "5" } } }
            ],
            "shows": [
                { "status": "dropped", "watched_episodes_count": 3, "last_watched_at": "2026-05-15T00:35:15Z", "user_rating": null,
                  "show": { "title": "Dull", "year": 2011, "ids": { "simkl": 7, "tvdb": 70626 } } }
            ],
            "anime": [
                { "status": "completed", "anime_type": "movie", "watched_episodes_count": 1, "last_watched_at": "1970-01-01T00:00:01Z",
                  "user_rating": null, "show": { "title": "Your Name", "ids": { "simkl": 9, "mal": "32281" } } }
            ]
        })
    }

    #[test]
    fn a_list_is_read_with_what_was_done() {
        let mut record = Record::default();
        take(&mut record, titles(&list()), true);
        let names: Vec<&str> = record.simkl.iter().map(|title| title.name.as_str()).collect();
        assert_eq!(
            names,
            ["Inception", "Dull", "Your Name"],
            "what's only planned isn't there"
        );
        assert_eq!(record.simkl[0].deed.rating, Some(9));
        assert_eq!(record.simkl[1].id, "simkl:tv/7");
        assert!(record.simkl[1].deed.dropped && record.simkl[1].show);
        assert!(!record.simkl[2].show, "an anime film is a film");
        assert_eq!(record.simkl[2].deed.last, None);
    }

    #[test]
    fn a_change_keeps_the_rest_and_the_details() {
        let mut record = Record::default();
        take(&mut record, titles(&list()), true);
        record.simkl[0] = detailed(
            record.simkl[0].clone(),
            &json!({ "director": "Christopher Nolan", "genres": ["Action"] }),
        );
        let change = json!({ "movies": [{ "status": "dropped", "movie": { "title": "Inception", "ids": { "simkl": 472214 } } }] });
        take(&mut record, titles(&change), false);
        assert_eq!(record.simkl.len(), 3);
        assert!(record.simkl[0].deed.dropped);
        assert_eq!(
            record.simkl[0].people,
            [("Christopher Nolan".to_owned(), "Director".to_owned())]
        );
    }

    #[tokio::test]
    async fn connecting_reads_the_list_once_and_then_only_changes() {
        let _config = ConfigDir::new("simkl-connecting-reads-the-list-once");
        let server = MockServer::start().await;
        let answer = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        Mock::given(method("POST"))
            .and(path("/oauth2/device"))
            .respond_with(answer(json!({ "device_code": "d", "user_code": "AB-CD", "verification_uri": "https://simkl.com/pin",
                "verification_uri_complete": "https://simkl.com/pin?user_code=AB-CD", "expires_in": 900, "interval": 0 })))
            .mount(&server)
            .await;
        Mock::given(path("/oauth2/token"))
            .and(body_string_contains("device_code=d"))
            .respond_with(ResponseTemplate::new(400).set_body_json(json!({ "error": "authorization_pending" })))
            .up_to_n_times(2)
            .with_priority(1)
            .mount(&server)
            .await;
        // Runs out within the day, so it's renewed before the first look.
        Mock::given(path("/oauth2/token"))
            .and(body_string_contains("device_code=d"))
            .respond_with(answer(
                json!({ "access_token": "first", "refresh_token": "r", "expires_in": 60 }),
            ))
            .mount(&server)
            .await;
        Mock::given(path("/oauth2/token"))
            .and(body_string_contains("refresh_token=r"))
            .respond_with(answer(
                json!({ "access_token": "second", "refresh_token": "r", "expires_in": 604_800 }),
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/sync/activities"))
            .and(header("authorization", "Bearer second"))
            .respond_with(answer(
                json!({ "all": "T1", "movies": { "all": "T1", "removed_from_list": "T0" } }),
            ))
            .up_to_n_times(2)
            .with_priority(1)
            .mount(&server)
            .await;
        Mock::given(path("/sync/activities"))
            .respond_with(answer(
                json!({ "all": "T2", "movies": { "all": "T2", "removed_from_list": "T0" } }),
            ))
            .mount(&server)
            .await;
        Mock::given(path("/sync/all-items"))
            .and(query_param_is_missing("date_from"))
            .and(query_param("client_id", "id"))
            .respond_with(answer(list()))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/sync/all-items"))
            .and(query_param("date_from", "T1"))
            .respond_with(answer(json!({})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/movies/472214"))
            .respond_with(answer(
                json!({ "director": "Christopher Nolan", "genres": ["Science Fiction"], "overview": "Dreams.",
                    "users_recommendations": [
                        { "type": "movie", "ids": { "simkl": 250822, "imdb": "tt0816692", "tmdb": "157336" } },
                        { "type": "tv", "ids": { "simkl": 3, "imdb": "tt3" } }
                    ] }),
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/tv/7"))
            .respond_with(answer(json!([])))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/anime/9"))
            .respond_with(answer(json!({ "genres": ["Romance"] })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/oauth2/revoke"))
            .respond_with(answer(json!({})))
            .expect(1)
            .mount(&server)
            .await;

        let account = format!("simkl-test-{}", std::process::id());
        let simkl = Simkl::at(
            &server.uri(),
            "id",
            &account,
            Credentials::new(Arc::new(Memory::default())),
        );
        assert!(!simkl.connected().await);
        assert!(matches!(simkl.sync().await, Err(Error::SignedOut)));
        let code = simkl.connect().await.unwrap();
        assert_eq!(code.url(), "https://simkl.com/pin?user_code=AB-CD");
        simkl.approved(&code).await.unwrap();
        assert!(simkl.connected().await);

        // The list and its details, then nothing new, then a change.
        for _ in 0..3 {
            simkl.sync().await.unwrap();
            simkl.detail().await;
        }
        let record = history::load(&account).await;
        assert_eq!(record.simkl.len(), 3);
        let inception = record.simkl.iter().find(|title| title.name == "Inception").unwrap();
        assert_eq!(inception.people[0].0, "Christopher Nolan");
        let leads = inception.leads.as_ref().unwrap();
        assert_eq!(leads.len(), 1, "only films");
        assert_eq!(leads[0]["tmdb"], "157336");
        assert_eq!(record.simkl_as_of["all"], "T2");

        simkl.disconnect().await;
        assert!(!simkl.connected().await);
        assert!(history::load(&account).await.simkl.is_empty());
        history::delete(&account);
    }
}
