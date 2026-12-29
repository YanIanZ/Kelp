use super::Dialog;
use crate::base::{ComfortError, ComfortResult, DialogId};
use std::collections::BTreeMap;

type Factory<C> = Box<dyn Fn(&C) -> ComfortResult<Dialog> + Send + Sync>;

/// Dialog factories by ID. `C` is the server-side data a dialog is built from,
/// so a navigation button can only name a dialog, never supply its contents.
pub struct DialogRegistry<C> {
    factories: BTreeMap<DialogId, Factory<C>>,
}

impl<C> Default for DialogRegistry<C> {
    fn default() -> Self {
        Self {
            factories: BTreeMap::new(),
        }
    }
}

impl<C> DialogRegistry<C> {
    pub fn register(
        &mut self,
        id: &str,
        factory: impl Fn(&C) -> ComfortResult<Dialog> + Send + Sync + 'static,
    ) -> ComfortResult<()> {
        let id = DialogId::parse(id)?;
        if self.factories.contains_key(&id) {
            return Err(ComfortError::conflict(format!("duplicate dialog {id}")));
        }
        self.factories.insert(id, Box::new(factory));
        Ok(())
    }
    pub fn ids(&self) -> impl Iterator<Item = &DialogId> {
        self.factories.keys()
    }
    pub fn create(&self, id: &DialogId, context: &C) -> ComfortResult<Dialog> {
        let factory = self
            .factories
            .get(id)
            .ok_or_else(|| ComfortError::not_found(format!("dialog {id}")))?;
        let dialog = factory(context)?;
        if dialog.id() != id {
            return Err(ComfortError::internal(format!(
                "dialog {id} built {}",
                dialog.id()
            )));
        }
        Ok(dialog)
    }
    /// Builds every dialog and resolves every navigation target.
    pub fn check(&self, context: &C) -> ComfortResult<()> {
        for id in self.factories.keys() {
            for button in self.create(id, context)?.buttons() {
                if let super::ButtonKind::Navigate(target) = &button.kind {
                    if !self.factories.contains_key(target) {
                        return Err(ComfortError::not_found(format!(
                            "{id} links to missing {target}"
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}
