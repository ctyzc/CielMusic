//! Аккаунты, в которые вошли на этом компьютере, и какой из них открыт.
//!
//! Токены лежат в одном зашифрованном файле `accounts.json`. До него был `session.json` с одним входом
//! в Яндекс: он читается, пока нового файла нет, и остаётся на месте для прежней версии программы,
//! пока из этого аккаунта не вышли.
//!
//! Данные первого аккаунта лежат прямо в папке программы, как раньше, а у каждого следующего своя
//! папка в `accounts`. Поэтому при обновлении ничего не переезжает.

use crate::error::ApiError;
use crate::login::{read_private, write_private};
use crate::service::Service;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub service: Service,
    pub uid: String,
    /// Имя в сервисе. Пусто, пока он его не назвал.
    pub name: String,
    pub access_token: String,
}
impl Account {
    /// Номера разных сервисов могут совпасть, поэтому сервис стоит впереди.
    pub fn id(&self) -> String {
        format!("{}:{}", self.service.key(), self.uid)
    }
}
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account(<redacted>)")
    }
}

/// То же без токена, для интерфейса.
#[derive(Clone, PartialEq, Eq)]
pub struct Known {
    pub id: String,
    pub service: Service,
    pub uid: String,
    pub name: String,
    pub active: bool,
}
impl Known {
    pub fn label(&self) -> &str {
        if self.name.is_empty() { &self.uid } else { &self.name }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Accounts {
    active: String,
    /// Чьи данные лежат прямо в папке программы. Остаётся и после выхода.
    home: String,
    list: Vec<Account>,
}
impl Accounts {
    fn active(&self) -> Option<&Account> {
        self.list.iter().find(|a| a.id() == self.active).or(self.list.first())
    }
}

/// Прежний `session.json`.
#[derive(Deserialize)]
struct OldSession {
    access_token: String,
    uid: String,
}

static WRITING: Mutex<()> = Mutex::new(());

/// Где всё это лежит. Другая папка нужна только тестам.
pub struct Store(PathBuf);

pub fn store() -> Store {
    Store(crate::user_data::data_dir())
}

impl Store {
    fn path(&self) -> PathBuf {
        self.0.join("accounts.json")
    }
    fn old_path(&self) -> PathBuf {
        self.0.join("session.json")
    }

    fn old(&self) -> Accounts {
        let Ok((old, _)) = read_private::<OldSession>(&self.old_path()) else { return Accounts::default() };
        if old.access_token.is_empty() {
            return Accounts::default();
        }
        let account = Account { uid: old.uid, access_token: old.access_token, ..Default::default() };
        Accounts { active: account.id(), home: account.id(), list: vec![account] }
    }

    /// Ошибка значит, что файл есть, но сейчас не открывается: тогда его нельзя и заменять.
    fn read(&self) -> Result<Accounts, ApiError> {
        let path = self.path();
        match fs::read(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(self.old()),
            Err(e) => return Err(e.into()),
            Ok(_) => (),
        }
        match read_private::<Accounts>(&path) {
            Ok((all, plain)) => {
                if plain {
                    write_private(&path, &all)?
                }
                Ok(all)
            }
            // Испорчен или зашифрован не этим пользователем: из него уже ничего не достать.
            Err(_) => {
                let _ = fs::copy(&path, path.with_extension("json.bak"));
                Ok(self.old())
            }
        }
    }

    fn change<T>(&self, change: impl FnOnce(&mut Accounts) -> T) -> Result<T, ApiError> {
        let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.read()?;
        let out = change(&mut all);
        write_private(&self.path(), &all)?;
        Ok(out)
    }

    fn look<T: Default>(&self, look: impl FnOnce(&Accounts) -> T) -> T {
        let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        self.read().map(|all| look(&all)).unwrap_or_default()
    }

    /// В том порядке, в котором в них вошли.
    pub fn all(&self) -> Vec<Known> {
        self.look(|all| {
            let active = all.active().map(Account::id);
            let known = |a: &Account| Known { id: a.id(), service: a.service, uid: a.uid.clone(), name: a.name.clone(), active: Some(a.id()) == active };
            all.list.iter().map(known).collect()
        })
    }

    pub fn active(&self) -> Option<Account> {
        self.look(|all| all.active().cloned())
    }

    /// Сохраняет вход и открывает его. Повторный вход заменяет прежний.
    pub fn add(&self, account: Account) -> Result<(), ApiError> {
        // Из аккаунта могли выйти ещё в прежней версии, а его данные остались.
        let before = crate::user_data::load_preferences_from(&self.0.join("prefs.json")).last_account;
        self.change(|all| {
            let id = account.id();
            if all.home.is_empty() {
                all.home = if before.is_empty() { id.clone() } else { format!("{}:{before}", Service::Yandex.key()) }
            }
            all.active = id.clone();
            match all.list.iter_mut().find(|a| a.id() == id) {
                Some(old) => *old = account,
                None => all.list.push(account),
            }
        })
    }

    /// Открывает другой аккаунт. `false`, если из него уже вышли.
    pub fn activate(&self, id: &str) -> Result<bool, ApiError> {
        self.change(|all| {
            let known = all.list.iter().any(|a| a.id() == id);
            if known {
                all.active = id.into()
            }
            known
        })
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), ApiError> {
        self.change(|all| {
            if let Some(a) = all.list.iter_mut().find(|a| a.id() == id) {
                a.name = name.into()
            }
        })
    }

    /// Выходит из аккаунта. Его данные остаются до следующего входа. `true`, если есть ещё другие.
    pub fn remove(&self, id: &str) -> Result<bool, ApiError> {
        // Сначала старый файл: иначе вход вернулся бы из него.
        if self.old().list.iter().any(|a| a.id() == id) {
            fs::remove_file(self.old_path())?
        }
        self.change(|all| {
            all.list.retain(|a| a.id() != id);
            !all.list.is_empty()
        })
    }

    /// Папка с очередью, историей и скачанным этого аккаунта.
    pub fn folder(&self, account: &Account) -> PathBuf {
        let id = account.id();
        let home = self.look(|all| all.home.clone());
        if home.is_empty() || home == id {
            return self.0.clone();
        }
        // Номер приходит с сервера, поэтому в имя папки идёт только безопасное.
        let safe: String = account.uid.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("_{b:02x}") }).collect();
        self.0.join("accounts").join(format!("{}-{safe}", account.service.key()))
    }
}

/// Лежат ли данные прямо в папке программы.
pub fn is_home(folder: &Path) -> bool {
    folder == crate::user_data::data_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(Store);
    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("imusic-accounts-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(Store(dir))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0 .0);
        }
    }
    fn account(uid: &str) -> Account {
        Account { uid: uid.into(), access_token: format!("token-{uid}"), ..Default::default() }
    }
    #[derive(Serialize)]
    struct Old {
        access_token: &'static str,
        uid: &'static str,
    }

    #[test]
    fn the_sign_in_of_the_old_version_goes_on_with_its_data() {
        let t = Temp::new("old");
        let s = &t.0;
        assert!(s.active().is_none() && s.all().is_empty());
        write_private(&s.old_path(), &Old { access_token: "token-1", uid: "1" }).unwrap();
        assert_eq!(s.active().unwrap().access_token, "token-1");
        assert!(!s.path().exists(), "to look changes nothing");

        s.add(account("2")).unwrap();
        assert_eq!(s.active().unwrap().uid, "2");
        assert_eq!(s.all().len(), 2);
        assert_eq!(s.folder(&account("1")), s.0, "its files stay where they were");
        assert_eq!(s.folder(&account("2")), s.0.join("accounts").join("yandex-2"));
        assert!(s.old_path().exists(), "the version before still finds it");

        assert!(s.remove("yandex:1").unwrap());
        assert!(!s.old_path().exists(), "no token is left behind");
        assert_eq!(s.folder(&account("1")), s.0, "it finds its data after signing in again");
        assert!(!s.remove("yandex:2").unwrap());
        assert!(s.active().is_none());
    }

    #[test]
    fn accounts_are_switched_renamed_and_replaced() {
        let t = Temp::new("switch");
        let s = &t.0;
        s.add(account("1")).unwrap();
        s.add(Account { service: Service::Spotify, ..account("1") }).unwrap();
        assert_eq!(s.active().unwrap().id(), "spotify:1", "the same number elsewhere is another account");
        assert!(s.activate("yandex:1").unwrap() && !s.activate("yandex:9").unwrap());
        assert_eq!(s.active().unwrap().id(), "yandex:1");
        s.rename("yandex:1", "Мира").unwrap();
        s.add(Account { access_token: "new".into(), name: "Мира".into(), ..account("1") }).unwrap();
        let all = s.all();
        assert_eq!((all.len(), all[0].label(), all[1].label(), all[0].active, all[1].active), (2, "Мира", "1", true, false));
        assert_eq!(s.active().unwrap().access_token, "new");
        assert!(s.remove("yandex:1").unwrap());
        assert_eq!(s.active().unwrap().id(), "spotify:1", "the next one opens");
    }

    #[test]
    fn data_of_somebody_who_signed_out_before_is_not_given_to_another() {
        let t = Temp::new("before");
        let s = &t.0;
        fs::write(s.0.join("prefs.json"), r#"{"last_account":"1"}"#).unwrap();
        s.add(account("2")).unwrap();
        assert_ne!(s.folder(&account("2")), s.0);
        assert_eq!(s.folder(&account("1")), s.0);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_replaced() {
        let t = Temp::new("broken");
        let s = &t.0;
        fs::create_dir(s.path()).unwrap();
        assert!(s.add(account("1")).is_err());
        fs::remove_dir(s.path()).unwrap();
        fs::write(s.path(), "broken").unwrap();
        s.add(account("1")).unwrap();
        assert_eq!(fs::read(s.path().with_extension("json.bak")).unwrap(), b"broken");
        assert_eq!(s.all().len(), 1);
    }

    #[test]
    fn a_folder_stays_inside_and_a_token_is_never_printed() {
        let t = Temp::new("names");
        t.0.add(account("1")).unwrap();
        let odd = [account("../../x"), account("a/b"), account("a_b")].map(|a| t.0.folder(&a));
        assert!(odd.iter().all(|f| f.parent() == Some(t.0 .0.join("accounts").as_path())), "{odd:?}");
        assert_ne!(odd[1], odd[2]);
        assert!(!format!("{:?}", account("7")).contains('7'));
    }
}
