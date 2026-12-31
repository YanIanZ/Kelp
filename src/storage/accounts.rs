//! Accounts and the small records that belong to them.
//!
//! Each is a single value that is replaced in one step. The parts and heads of larger
//! values would let two registrations of the same name overwrite each other's parts.
use super::*;
use crate::players::Persona;
use crate::social::Mailbox;
use comfort::prelude::ErrorKind;

const fn small(kind: &'static str) -> Schema {
    Schema {
        kind,
        migrations: &[],
        max_bytes: 4096,
    }
}
const ACCOUNT: Schema = small("account");
/// From a name in small letters to the ID.
const NAME: Schema = small("account-name");
const POINT: Schema = small("checkpoint");
const STYLE: Schema = small("dialog-style");
/// Five pages of 256 characters, which may need four bytes each.
const PERSONA: Schema = Schema {
    max_bytes: 16 * 1024,
    ..small("persona")
};
const MAIL: Schema = Schema {
    max_bytes: 1 << 20,
    ..small("mailbox")
};
const LOGINS: Schema = Schema {
    max_bytes: 1 << 20,
    ..small("logins")
};

/// What a login needs. The password hash is sensitive, so there is no `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// As it was typed at the registration.
    pub name: String,
    pub phc: String,
}

/// Where a player continues: a world, a column and the floor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub world: String,
    pub x: u32,
    pub floor: u32,
}

const MOST_TRIES: usize = 32;

fn index(name: &str) -> String {
    name.to_ascii_lowercase()
}

impl Repository<'_> {
    async fn set<T: Serialize>(
        &self,
        schema: &Schema,
        key: &str,
        value: &T,
        expected: Option<Version>,
    ) -> ComfortResult<()> {
        let (bytes, expected) = (schema.encode(value)?.into(), expected.map(|v| v.0));
        self.store
            .put_cas(StorageActor::System, schema.kind, key, bytes, expected)
            .await
            .map(drop)
    }
    async fn find<T: serde::de::DeserializeOwned>(
        &self,
        schema: &Schema,
        key: &str,
    ) -> ComfortResult<Option<T>> {
        let found = self.store.get(schema.kind, key).await?;
        found.map(|(bytes, _)| schema.decode(&bytes)).transpose()
    }

    /// The ID is reserved first and the name published last. Without its name a record is
    /// no account, and its ID is never given to anyone else.
    pub async fn add_account(&self, id: AccountId, account: &Account) -> ComfortResult<()> {
        let (key, name) = (id.get().to_string(), index(&account.name));
        self.set(&ACCOUNT, &key, account, Some(Version::NEW))
            .await?;
        let published = self.set(&NAME, &name, &id.get(), Some(Version::NEW)).await;
        let Err(error) = published else {
            return Ok(());
        };
        // After any other error the name may be there, so the record has to stay.
        if self
            .find::<u64>(&NAME, &name)
            .await?
            .is_some_and(|n| n != id.get())
        {
            self.store
                .delete(StorageActor::System, ACCOUNT.kind, &key)
                .await?;
            return Err(ComfortError::conflict("name unavailable"));
        }
        Err(error)
    }
    /// Replaces whatever is there. Only for moving accounts into a database that no server
    /// has used for logins yet.
    pub async fn import_account(&self, id: AccountId, account: &Account) -> ComfortResult<()> {
        self.set(&ACCOUNT, &id.get().to_string(), account, None)
            .await?;
        self.set(&NAME, &index(&account.name), &id.get(), None)
            .await
    }
    pub async fn account_named(&self, name: &str) -> ComfortResult<Option<(AccountId, Account)>> {
        let name = index(name);
        let Some(id) = self.find::<u64>(&NAME, &name).await? else {
            return Ok(None);
        };
        let account = self.find::<Account>(&ACCOUNT, &id.to_string()).await?;
        match (AccountId::new(id), account) {
            (Some(id), Some(account)) if index(&account.name) == name => Ok(Some((id, account))),
            _ => Err(ComfortError::storage("damaged account")),
        }
    }
    pub async fn account_name(&self, id: AccountId) -> ComfortResult<Option<String>> {
        let key = id.get().to_string();
        let Some(Account { name, .. }) = self.find::<Account>(&ACCOUNT, &key).await? else {
            return Ok(None);
        };
        let published = self.find::<u64>(&NAME, &index(&name)).await?;
        Ok((published == Some(id.get())).then_some(name))
    }

    pub async fn save_point(&self, id: AccountId, point: &Point) -> ComfortResult<()> {
        self.set(&POINT, &id.get().to_string(), point, None).await
    }
    pub async fn load_point(&self, id: AccountId) -> ComfortResult<Option<Point>> {
        self.find(&POINT, &id.get().to_string()).await
    }
    pub async fn save_style(&self, id: AccountId, style: &str) -> ComfortResult<()> {
        self.set(&STYLE, &id.get().to_string(), &style, None).await
    }
    pub async fn load_style(&self, id: AccountId) -> ComfortResult<Option<String>> {
        self.find(&STYLE, &id.get().to_string()).await
    }
    pub async fn save_persona(&self, id: AccountId, persona: &Persona) -> ComfortResult<()> {
        self.set(&PERSONA, &id.get().to_string(), persona, None)
            .await
    }
    pub async fn load_persona(&self, id: AccountId) -> ComfortResult<Persona> {
        let found = self.find(&PERSONA, &id.get().to_string()).await?;
        Ok(found.unwrap_or_default())
    }
    pub async fn load_mailbox(&self, id: AccountId) -> ComfortResult<Mailbox> {
        let found = self.find(&MAIL, &id.get().to_string()).await?;
        Ok(found.unwrap_or_default())
    }
    /// Changes what is there by then. Others may write to the same mailbox at the same time,
    /// so `change` can run more than once.
    pub async fn change_mailbox<T>(
        &self,
        id: AccountId,
        change: impl Fn(&mut Mailbox) -> ComfortResult<T>,
    ) -> ComfortResult<T> {
        let key = id.get().to_string();
        for _ in 0..MOST_TRIES {
            let (mut mailbox, version) = match self.store.get(MAIL.kind, &key).await? {
                Some((bytes, version)) => (MAIL.decode::<Mailbox>(&bytes)?, Version(version)),
                None => (Mailbox::default(), Version::NEW),
            };
            let result = change(&mut mailbox)?;
            match self.set(&MAIL, &key, &mailbox, Some(version)).await {
                Ok(()) => return Ok(result),
                Err(e) if e.kind() == ErrorKind::Conflict => {}
                Err(e) => return Err(e),
            }
        }
        Err(ComfortError::rate_limited("This mailbox is busy."))
    }

    /// Logins that browsers may use after a restart, digests only.
    pub async fn save_logins(&self, logins: &str) -> ComfortResult<()> {
        self.set(&LOGINS, "all", &logins, None).await
    }
    /// Nobody is logged in any more.
    pub async fn forget_logins(&self) -> ComfortResult<()> {
        let gone = self.store.delete(StorageActor::System, LOGINS.kind, "all");
        gone.await.map(drop)
    }
    pub async fn load_logins(&self) -> ComfortResult<Option<String>> {
        self.find(&LOGINS, "all").await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use comfort::prelude::WalStorage;

    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }
    fn account(name: &str) -> Account {
        Account {
            name: name.into(),
            phc: format!("$argon2id$of {name}"),
        }
    }

    #[tokio::test]
    async fn a_name_belongs_to_one_account_and_keeps_its_spelling() -> ComfortResult<()> {
        let store = WalStorage::in_memory();
        let repo = Repository::new(&store);
        let (a, b) = (account("Test01"), account("TEST01"));
        let (first, second) =
            tokio::join!(repo.add_account(who(1), &a), repo.add_account(who(2), &b));
        assert!(first.is_ok() != second.is_ok());
        let (id, won) = repo.account_named("tEST01").await?.unwrap();
        assert!(won == if first.is_ok() { a } else { b });
        assert_eq!(repo.account_name(id).await?, Some(won.name));
        // The other record is gone, and an ID in use is not given away.
        assert_eq!(repo.account_name(who(3 - id.get())).await?, None);
        assert!(repo.add_account(id, &account("Other")).await.is_err());
        assert!(repo.account_named("Other").await?.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn letters_that_arrive_together_are_all_there() -> ComfortResult<()> {
        let store = WalStorage::in_memory();
        let repo = Repository::new(&store);
        let post =
            |n: u64| repo.change_mailbox(who(9), move |m| m.deliver(Some(who(n)), "Hi", None, n));
        let (a, b, c) = tokio::join!(post(1), post(2), post(3));
        let mut ids = [a?, b?, c?];
        ids.sort_unstable();
        assert_eq!(ids, [1, 2, 3]);
        assert_eq!(repo.load_mailbox(who(9)).await?.unread(), 3);
        // A refusal changes nothing.
        assert!(repo.change_mailbox(who(9), |m| m.delete(7)).await.is_err());
        assert_eq!(repo.load_mailbox(who(9)).await?.letters().len(), 3);
        Ok(())
    }

    #[tokio::test]
    async fn an_unfinished_registration_is_no_account() -> ComfortResult<()> {
        let store = WalStorage::in_memory();
        let repo = Repository::new(&store);
        // Stopped between the record and its name.
        repo.set(&ACCOUNT, "1", &account("Test01"), None).await?;
        assert!(repo.account_named("Test01").await?.is_none());
        assert_eq!(repo.account_name(who(1)).await?, None);
        repo.add_account(who(2), &account("Test01")).await?;
        assert_eq!(repo.account_name(who(1)).await?, None);
        assert_eq!(repo.account_named("test01").await?.unwrap().0, who(2));
        // A name that leads nowhere is damage and not an unknown player.
        repo.set(&NAME, "ghost", &9u64, None).await?;
        assert!(repo.account_named("Ghost").await.is_err());
        Ok(())
    }
}
