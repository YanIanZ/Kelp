use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId, ItemId};
use crate::text::TextRules;
use serde::{Deserialize, Serialize};

/// Goods that came with a letter. They are in a container of the economy, which alone decides
/// whether they still wait: only while it has goods and this revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parcel {
    pub container: ContainerId,
    pub revision: u64,
    pub item: ItemId,
    pub count: u32,
    /// Gems that came with the goods, held in a container or in the purse. Zero for goods only.
    #[serde(default)]
    pub gems: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    pub id: u64,
    /// `None` for letters from the server.
    pub from: Option<AccountId>,
    pub body: String,
    pub sent_at: u64,
    pub read: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parcel: Option<Parcel>,
    /// A note for making room. It may be missing for goods that are gone.
    #[serde(default)]
    pub taken: bool,
    /// Gems that came with the letter. They are in the purse already, so this is only a note
    /// of what the ledger stored.
    #[serde(default)]
    pub gems: u64,
}
impl Letter {
    fn may_go(&self) -> bool {
        self.parcel.is_none() || self.taken
    }
}

/// Letters of one account, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mailbox {
    letters: Vec<Letter>,
    next: u64,
}

impl Mailbox {
    /// Letters without goods. Those with goods come on top, up to [`Self::MOST`] in all.
    pub const CAPACITY: usize = 50;
    pub const MOST: usize = 200;
    /// Unread letters from one player.
    pub const UNREAD: usize = 5;
    pub const LIFE_MS: u64 = 30 * 86_400_000;
    pub const BODY: TextRules = TextRules::line(1, 200);

    /// Puts a letter in. If there is no room, the oldest one that was read makes some.
    pub fn deliver(
        &mut self,
        from: Option<AccountId>,
        body: &str,
        parcel: Option<Parcel>,
        now: u64,
    ) -> ComfortResult<u64> {
        // Goods are there already, so their letter is only checked for its text.
        if parcel.is_none() || !body.is_empty() {
            Self::BODY.check(body)?;
        }
        self.expire(now);
        let unread = |l: &&Letter| from.is_some() && l.from == from && !l.read;
        if parcel.is_none() && self.letters.iter().filter(unread).count() >= Self::UNREAD {
            return Err(ComfortError::limit_exceeded(
                "This player has not read your last letters yet.",
            ));
        }
        let most = match parcel {
            Some(_) => Self::MOST,
            None => Self::CAPACITY,
        };
        if self.letters.len() >= most {
            let old = self.letters.iter().position(|l| l.read && l.may_go());
            let full = || ComfortError::limit_exceeded("This mailbox is full.");
            self.letters.remove(old.ok_or_else(full)?);
        }
        self.next += 1;
        self.letters.push(Letter {
            id: self.next,
            from,
            body: body.into(),
            sent_at: now,
            read: false,
            parcel,
            taken: false,
            gems: 0,
        });
        Ok(self.next)
    }
    pub fn letters(&self) -> &[Letter] {
        &self.letters
    }
    pub fn unread(&self) -> usize {
        self.letters.iter().filter(|l| !l.read).count()
    }
    pub fn get(&self, id: u64) -> ComfortResult<&Letter> {
        let found = self.letters.iter().find(|l| l.id == id);
        found.ok_or_else(|| ComfortError::not_found("this letter is gone"))
    }
    fn find(&mut self, id: u64) -> ComfortResult<&mut Letter> {
        let found = self.letters.iter_mut().find(|l| l.id == id);
        found.ok_or_else(|| ComfortError::not_found("this letter is gone"))
    }
    pub fn read(&mut self, id: u64) -> ComfortResult<&Letter> {
        let letter = self.find(id)?;
        letter.read = true;
        Ok(letter)
    }
    /// Notes the gems that came with a letter. Call it right after delivering it, so the
    /// list of letters can say what was sent.
    pub fn gems(&mut self, id: u64, gems: u64) -> ComfortResult<()> {
        let letter = self.find(id)?;
        letter.gems = gems;
        Ok(())
    }
    /// Notes that the goods were taken. Call it afterwards. Nothing depends on it.
    pub fn taken(&mut self, id: u64) -> ComfortResult<()> {
        let letter = self.find(id)?;
        (letter.read, letter.taken) = (true, true);
        Ok(())
    }
    /// Ask the economy first whether goods still wait.
    pub fn delete(&mut self, id: u64) -> ComfortResult<()> {
        self.find(id)?;
        self.letters.retain(|l| l.id != id);
        Ok(())
    }
    /// Removes old letters. Those whose goods were not taken stay.
    pub fn expire(&mut self, now: u64) -> usize {
        let before = self.letters.len();
        self.letters
            .retain(|l| now < l.sent_at.saturating_add(Self::LIFE_MS) || !l.may_go());
        before - self.letters.len()
    }
}
