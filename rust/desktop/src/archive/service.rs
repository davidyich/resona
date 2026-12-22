use super::{Draft, Language, Mode, connected, interval, strval};
use gpui::App;
use resona_library::{
    Error, Library, Result,
    sync::{
        Cloudflare, GitHub, Options, PendingSync, SyncSnapshot, Transport, check_connection,
        repository,
    },
};
use serde_json::{Value, json};

pub(super) struct Connection {
    pub cloud: bool,
    endpoint: String,
    repo: String,
    token: String,
    passphrase: String,
    pub encrypted: bool,
    audio: bool,
    interval: u64,
    mode: Mode,
}

pub(super) enum Outcome {
    Probe(bool),
    Transfer(Box<PendingSync>),
}

impl Connection {
    pub fn saved(p: &Value) -> Result<Self> {
        if !connected(p) {
            return Err(Error::Connection);
        }
        let encrypted = p["encrypted"] != false;
        Ok(Self {
            cloud: p["syncProvider"] == "cloudflare",
            endpoint: strval(&p["syncEndpoint"]).trim().to_owned(),
            repo: strval(&p["repo"]).trim().to_owned(),
            token: strval(&p["keys"]["token"]).trim().to_owned(),
            encrypted,
            passphrase: if encrypted {
                strval(&p["keys"]["passphrase"]).to_owned()
            } else {
                String::new()
            },
            audio: p["audio"] == true,
            interval: interval(p),
            mode: Mode::Normal,
        })
    }

    pub fn draft(d: &Draft, lib: &Library, cx: &App) -> Result<Self> {
        let p = lib.settings();
        let token = d.token.read(cx).value().trim();
        if connected(p) {
            let mut connection = Self::saved(p)?;
            if !token.is_empty() {
                connection.token = token.to_string()
            }
            connection.audio = d.audio;
            connection.interval = d.interval;
            return Ok(connection);
        }
        let repo = d.repo.read(cx).value().trim();
        let repo = if d.cloud {
            repo.to_owned()
        } else {
            repository(repo)?
        };
        if token.is_empty() || repo.is_empty() {
            return Err(Error::Connection);
        }
        let passphrase = if !d.encrypted {
            String::new()
        } else if lib.encrypted() && (!d.existing || d.reuse_local) {
            lib.library_password()?.to_string()
        } else if d.existing {
            d.password.read(cx).value().to_owned()
        } else {
            d.generated.clone().ok_or(Error::Authentication)?
        };
        if d.encrypted && (passphrase.trim().is_empty() || passphrase.encode_utf16().count() > 4096)
        {
            return Err(Error::Authentication);
        }
        Ok(Self {
            cloud: d.cloud,
            repo,
            endpoint: d.endpoint.read(cx).value().trim().to_owned(),
            token: token.to_string(),
            encrypted: d.encrypted,
            audio: d.audio,
            interval: d.interval,
            passphrase,
            mode: if d.existing {
                Mode::Existing
            } else {
                Mode::New
            },
        })
    }

    pub fn patch(&self) -> Value {
        let mut patch = json!({
            "importedArchive": null,
            "repo":self.repo,"syncEndpoint":self.endpoint,"syncProvider":if self.cloud{"cloudflare"}else{"github"},
            "encrypted":self.encrypted,"audio":self.audio,"autoSync":self.interval>0,
            "keys":{"token":self.token,"passphrase":self.passphrase},
        });
        // Off disables scheduling without overwriting the saved period.
        if self.interval > 0 {
            patch["syncMinutes"] = self.interval.into();
        }
        patch
    }

    pub fn run(
        &self,
        snapshot: Option<SyncSnapshot>,
        lifetime: std::sync::Weak<()>,
    ) -> Result<Outcome> {
        if self.cloud {
            self.send(
                &mut Cloudflare::new(&self.endpoint, &self.repo, &self.token)?
                    .while_active(lifetime),
                snapshot,
            )
        } else {
            self.send(
                &mut GitHub::new(&self.repo, &self.token)?.while_active(lifetime),
                snapshot,
            )
        }
    }

    pub(super) fn send(
        &self,
        remote: &mut impl Transport,
        snapshot: Option<SyncSnapshot>,
    ) -> Result<Outcome> {
        let options = Options {
            encrypted: self.encrypted,
            passphrase: &self.passphrase,
            audio: self.audio,
            mode: self.mode,
        };
        if let Some(snapshot) = snapshot {
            Ok(Outcome::Transfer(Box::new(
                snapshot.transfer(remote, options)?,
            )))
        } else {
            Ok(Outcome::Probe(check_connection(remote, options)?))
        }
    }
}

pub(super) fn explain(error: Error, l: Language, cloud: bool) -> String {
    match error{
        Error::Connection=>l.t("Проверьте адрес, токен и подключение к сети.","Check the destination, token and network connection."),
        Error::NotPrivate=>l.t("Выберите приватный репозиторий GitHub.","Choose a private GitHub repository."),
        Error::Http(401)=>l.t("Сервис отклонил токен. Проверьте, действует ли он.","The service rejected the token. Check that it is still valid."),
        Error::Http(403|404) if cloud=>l.t("Проверьте адрес Worker, ID библиотеки и токен.","Check the Worker endpoint, library ID and token."),
        Error::Http(403|404)=>l.t("Проверьте owner/repo и права токена на чтение и запись Contents.","Check owner/repo and the token’s read and write access to Contents."),
        Error::Http(429)=>l.t("Достигнут лимит запросов. Повторите позже.","Rate limit reached. Try again later."),
        Error::Changed=>l.t("Библиотека или архив изменились. Проверьте режим подключения и повторите синхронизацию.","The library or archive changed. Check the connection mode and sync again."),
        Error::Authentication=>l.t("Проверьте пароль Resona и целостность архива.","Check your Resona password and the archive integrity."),
        Error::EncryptionMismatch=>l.t("Режим шифрования не совпадает с архивом.","The encryption setting does not match the archive."),
        Error::InvalidArchive=>l.t("Не удалось проверить содержимое архива Resona.","Could not verify the Resona archive."),
        _=>l.t("Не удалось выполнить синхронизацию. Проверьте доступ к библиотеке.","Sync failed. Check access to the library."),
    }.into()
}
