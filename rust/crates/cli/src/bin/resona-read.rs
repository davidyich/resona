//! Read a local Resona Git archive, including older plaintext manifests.
//! No calls to the desktop, no checkout, no network fetches.
use resona_library::{
    Error,
    crypto::Envelope,
    sync::{Manifest, verify_blob},
};
use std::{
    env,
    io::{self, IsTerminal, Read, Write},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
};
use zeroize::Zeroizing;

const LIMIT: u64 = 100 * 1024 * 1024;
const HELP: &str = "Чтение локального клона Resona

resona-read --repo ПУТЬ [--ref ВЕТКА_ИЛИ_КОММИТ] [--id UUID] [--audio ИМЯ.flac] [--archived-objects]

Без --id выводится JSON-массив записей, с --id — одна запись.
С --audio и --id в stdout выводится FLAC.
С --archived-objects выводятся удалённые объекты. --id фильтрует их по исходной записи.
Фраза берётся из RESONA_PASSPHRASE или запрашивается в терминале без эха.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
struct Args {
    repo: PathBuf,
    reference: Option<String>,
    id: Option<String>,
    audio: Option<String>,
    archived: bool,
    help: bool,
}
impl Args {
    fn parse() -> Result<Self> {
        let mut args = env::args().skip(1);
        let mut out = Self::default();
        while let Some(arg) = args.next() {
            let (flag, value) = arg
                .split_once('=')
                .map_or((arg.as_str(), None), |(k, v)| (k, Some(v.to_owned())));
            let mut parameter = || {
                value
                    .clone()
                    .or_else(|| args.next().filter(|s| !s.starts_with('-')))
                    .ok_or("Укажите значение параметра")
            };
            match flag {
                "--help" | "-h" if value.is_none() => out.help = true,
                "--archived-objects" if value.is_none() => out.archived = true,
                "--repo" => out.repo = parameter()?.into(),
                "--ref" => out.reference = Some(parameter()?),
                "--id" => out.id = Some(parameter()?),
                "--audio" => out.audio = Some(parameter()?),
                _ => return Err("Проверьте параметры resona-read --help"),
            }
        }
        if !out.help {
            if out.repo.as_os_str().is_empty() {
                return Err("Укажите путь к локальному клону через --repo");
            }
            if out.audio.is_some() && out.archived {
                return Err("Выберите аудио или архив объектов");
            }
            if out.audio.is_some() && out.id.is_none() {
                return Err("Для --audio укажите --id записи");
            }
        }
        Ok(out)
    }
}

struct Repo(PathBuf);
impl Repo {
    fn open(path: PathBuf) -> Result<Self> {
        // Do not let Git discover another repository above an empty directory.
        let path = path
            .canonicalize()
            .map_err(|_| "Не удалось найти локальный клон")?;
        if !path.join(".git").exists()
            && !(path.join("HEAD").is_file() && path.join("objects").is_dir())
        {
            return Err("Не удалось найти локальный клон");
        }
        Ok(Self(path))
    }
    fn read(&self, args: &[&str], error: &'static str) -> Result<Vec<u8>> {
        let mut git = Command::new("git");
        for (key, _) in env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                git.env_remove(key);
            }
        }
        let mut child = git
            .current_dir(&self.0)
            .args(["--no-pager", "--no-replace-objects"])
            .args(args)
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env_remove("RESONA_PASSPHRASE")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| error)?;
        let mut bytes = Vec::new();
        let data = child
            .stdout
            .take()
            .ok_or(error)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes);
        if data.is_err() || bytes.len() as u64 > LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        if !child.wait().map_err(|_| error)?.success() {
            return Err(error);
        }
        Ok(bytes)
    }
    fn resolve(&self, name: &str, error: &'static str) -> Result<String> {
        let bytes = self.read(&["rev-parse", "--verify", "--end-of-options", name], error)?;
        let id = std::str::from_utf8(&bytes).map_err(|_| error)?.trim();
        if !matches!(id.len(), 40 | 64) || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("Git вернул некорректный идентификатор объекта");
        }
        Ok(id.to_owned())
    }
    fn blob(&self, name: &str, sha: &str, error: &'static str) -> Result<Vec<u8>> {
        let bytes = self.read(&["cat-file", "blob", name], error)?;
        verify_blob(sha, &bytes).map_err(|_| "Нарушена целостность объекта Git")?;
        Ok(bytes)
    }
}

fn password() -> Result<Zeroizing<String>> {
    if let Ok(value) = env::var("RESONA_PASSPHRASE")
        && !value.is_empty()
    {
        return Ok(Zeroizing::new(value));
    }
    if !io::stdin().is_terminal() {
        return Err("Укажите фразу через RESONA_PASSPHRASE или запустите команду в терминале");
    }
    rpassword::prompt_password("Фраза шифрования: ")
        .map(Zeroizing::new)
        .map_err(|_| "Ввод фразы отменён")
}

fn run() -> Result<()> {
    let args = Args::parse()?;
    if args.help {
        println!("{HELP}");
        return Ok(());
    }
    let repo = Repo::open(args.repo)?;
    let commit = repo.resolve(
        &format!("{}^{{commit}}", args.reference.as_deref().unwrap_or("HEAD")),
        "Не удалось найти коммит в локальном клоне",
    )?;
    let manifest = repo.resolve(
        &format!("{commit}:.resona-sync-v1"),
        "В локальном коммите отсутствует манифест Resona",
    )?;
    let bytes = repo.blob(
        &manifest,
        &manifest,
        "В локальном клоне отсутствует манифест Resona",
    )?;
    let encrypted = Envelope::is_encrypted(&bytes);
    let passphrase = if encrypted {
        password()?
    } else {
        Zeroizing::new(String::new())
    };
    let envelope = Envelope::open(encrypted, &passphrase, Some(&bytes))
        .map_err(|_| "Не удалось открыть архив Resona")?;
    drop(passphrase);
    let archive = Manifest::decode(&bytes, &envelope)
        .map_err(|_| "Проверьте пароль и целостность архива Resona")?;
    let mut output = io::stdout().lock();
    let write_error = "Не удалось вывести результат";
    let result = if args.archived {
        let objects = archive
            .object_archive
            .iter()
            .filter(|entry| args.id.as_ref().is_none_or(|id| entry["entryId"] == *id))
            .collect::<Vec<_>>();
        serde_json::to_writer_pretty(&mut output, &objects)
    } else if let (Some(name), Some(id)) = (&args.audio, &args.id) {
        let data = archive
            .read_audio(&envelope, id, name, |sha| {
                let path = format!("{commit}:.resona-sync-objects/{sha}");
                repo.blob(&path, sha, "В локальном клоне отсутствует объект аудио")
                    .map_err(|_| Error::InvalidArchive)
            })
            .map_err(|e| {
                if matches!(e, Error::NotFound) {
                    "Аудиофайл отсутствует в архиве Resona"
                } else {
                    "Нарушена целостность аудио Resona"
                }
            })?;
        return output.write_all(&data).map_err(|_| write_error);
    } else if let Some(id) = args.id {
        let (entry, _) = archive
            .items
            .iter()
            .find(|(e, _)| e["id"] == id)
            .ok_or("Запись отсутствует в архиве")?;
        serde_json::to_writer_pretty(&mut output, entry)
    } else {
        let all = archive
            .items
            .iter()
            .map(|(entry, _)| entry)
            .collect::<Vec<_>>();
        serde_json::to_writer_pretty(&mut output, &all)
    };
    result.map_err(|_| write_error)?;
    writeln!(output).map_err(|_| write_error)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
