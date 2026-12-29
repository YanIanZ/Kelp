//! What Kelp needs from Nemo, expressed as traits, plus an offline stand-in.
//! Nemo implements HTTPS, discovery and distribution. None of that is here.
//!
//! The documents used here are Kelp's own and only the stand-in produces them. The
//! format real Nemo publishes is read by [`super::registry`].
use crate::base::{AccountId, ComfortError, ComfortResult};
use crate::effects::AssetManifest;
use crate::items::ItemCatalog;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

pub type Pending<'a, T> = Pin<Box<dyn Future<Output = ComfortResult<T>> + Send + 'a>>;

/// Result of an authentication Nemo has completed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub account: AccountId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceHealth {
    Ready,
    /// New sessions are refused. The text is shown to players.
    Maintenance(String),
}

pub trait Nemo: Send + Sync {
    /// Exchanges a one-time ticket. A second use must fail.
    fn redeem<'a>(&'a self, ticket: &'a str) -> Pending<'a, Identity>;
    fn health(&self) -> Pending<'_, ServiceHealth>;
    /// Increases whenever items or assets change.
    fn content_version(&self) -> Pending<'_, u64>;
    /// Documents in the `kelp-items` and `kelp-assets` formats.
    fn items(&self) -> Pending<'_, Vec<u8>>;
    fn assets(&self) -> Pending<'_, Vec<u8>>;
}

/// Mutually consistent content.
#[derive(Clone, Debug, Default)]
pub struct Content {
    pub version: u64,
    pub items: ItemCatalog,
    pub assets: AssetManifest,
}

impl Content {
    /// Loads and validates everything before returning. On any error the caller
    /// keeps using the content it already has.
    pub async fn load(source: &dyn Nemo) -> ComfortResult<Self> {
        let version = source.content_version().await?;
        let items = ItemCatalog::from_json(&source.items().await?).map_err(|issues| {
            let first = issues.first().map(ToString::to_string).unwrap_or_default();
            ComfortError::validation(format!("{} item problems, first: {first}", issues.len()))
        })?;
        let assets = AssetManifest::from_json(&source.assets().await?)?;
        if assets.content_version != version || source.content_version().await? != version {
            return Err(ComfortError::conflict("content changed while loading"));
        }
        if let Some(missing) = items
            .iter()
            .find(|i| i.asset.as_ref().is_some_and(|a| assets.get(a).is_none()))
        {
            return Err(ComfortError::validation(format!(
                "{} refers to a missing asset",
                missing.slug
            )));
        }
        Ok(Self {
            version,
            items,
            assets,
        })
    }
}

/// Stand-in for development and tests. Passing with it is no evidence that the real
/// service works, see [`ContentSource`](super::registry::ContentSource).
pub struct MockNemo {
    tickets: std::sync::Mutex<BTreeMap<String, Identity>>,
    pub health: ServiceHealth,
    pub version: u64,
    pub items: Vec<u8>,
    pub assets: Vec<u8>,
}

impl MockNemo {
    pub fn new(items: &ItemCatalog, assets: &AssetManifest) -> ComfortResult<Self> {
        Ok(Self {
            tickets: std::sync::Mutex::default(),
            health: ServiceHealth::Ready,
            version: assets.content_version,
            items: items.to_json()?,
            assets: assets.to_json()?,
        })
    }
    pub fn issue(&self, ticket: &str, identity: Identity) {
        self.tickets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(ticket.into(), identity);
    }
}

impl Nemo for MockNemo {
    fn redeem<'a>(&'a self, ticket: &'a str) -> Pending<'a, Identity> {
        Box::pin(async move {
            if self.health != ServiceHealth::Ready {
                return Err(ComfortError::overloaded("maintenance"));
            }
            let found = self
                .tickets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(ticket);
            found.ok_or_else(|| ComfortError::unauthorized("invalid ticket"))
        })
    }
    fn health(&self) -> Pending<'_, ServiceHealth> {
        Box::pin(async { Ok(self.health.clone()) })
    }
    fn content_version(&self) -> Pending<'_, u64> {
        Box::pin(async { Ok(self.version) })
    }
    fn items(&self) -> Pending<'_, Vec<u8>> {
        Box::pin(async { Ok(self.items.clone()) })
    }
    fn assets(&self) -> Pending<'_, Vec<u8>> {
        Box::pin(async { Ok(self.assets.clone()) })
    }
}
