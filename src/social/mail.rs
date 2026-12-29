use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId};
use crate::text::TextRules;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    pub id: u64,
    /// `None` for letters from the server.
    pub from: Option<AccountId>,
    pub subject: String,
    pub body: String,
    pub sent_at: u64,
    pub expires_at: u64,
    pub read: bool,
    /// Mail container with attached items. Claim them through the economy.
    pub attachment: Option<ContainerId>,
}

/// Letters of one account, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mailbox {
    letters: Vec<Letter>,
    next: u64,
}

impl Mailbox {
    pub const CAPACITY: usize = 100;

    pub fn deliver(
        &mut self,
        from: Option<AccountId>,
        subject: &str,
        body: &str,
        attachment: Option<ContainerId>,
        now: u64,
        expires_at: u64,
    ) -> ComfortResult<u64> {
        TextRules::line(1, 64).check(subject)?;
        TextRules {
            multiline: true,
            ..TextRules::line(0, 1000)
        }
        .check(body)?;
        if self.letters.len() >= Self::CAPACITY {
            return Err(ComfortError::limit_exceeded("mailbox is full"));
        }
        self.next += 1;
        self.letters.push(Letter {
            id: self.next,
            from,
            subject: subject.into(),
            body: body.into(),
            sent_at: now,
            expires_at,
            read: false,
            attachment,
        });
        Ok(self.next)
    }
    pub fn letters(&self) -> &[Letter] {
        &self.letters
    }
    fn find(&mut self, id: u64) -> ComfortResult<&mut Letter> {
        self.letters
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or_else(|| ComfortError::not_found("letter"))
    }
    pub fn read(&mut self, id: u64) -> ComfortResult<&Letter> {
        let letter = self.find(id)?;
        letter.read = true;
        Ok(letter)
    }
    /// Call after the attached items were moved.
    pub fn detach(&mut self, id: u64) -> ComfortResult<Option<ContainerId>> {
        Ok(self.find(id)?.attachment.take())
    }
    pub fn delete(&mut self, id: u64) -> ComfortResult<()> {
        if self.find(id)?.attachment.is_some() {
            return Err(ComfortError::conflict("take the attached items first"));
        }
        self.letters.retain(|l| l.id != id);
        Ok(())
    }
    /// Removes expired letters. Those with attachments stay until emptied.
    pub fn expire(&mut self, now: u64) -> usize {
        let before = self.letters.len();
        self.letters
            .retain(|l| now < l.expires_at || l.attachment.is_some());
        before - self.letters.len()
    }
}
