//! Players waiting for a world that is being created. The simulation goes on, and the
//! request is handled again, with every check, once the world is stored.
use super::*;
use crate::logon::failed_entry;

/// Longer than the store may take to refuse, shorter than players wait.
const PATIENCE: Duration = Duration::from_secs(10);

/// At most one per connection. It ends together with the connection, so nobody else
/// in the same slot can receive its answer.
pub(super) struct Arrival {
    slot: usize,
    world: WorldId,
    owner: Option<AccountId>,
    wire: Vec<u8>,
    since: Instant,
}

impl Arrival {
    pub(super) fn slot(&self) -> usize {
        self.slot
    }
}

impl Connections {
    /// Notes a request to enter a new world. The answer comes later.
    pub(super) async fn await_world(
        &mut self,
        state: &EngineState,
        slot: usize,
        world: WorldId,
        owner: Option<AccountId>,
        wire: &[u8],
    ) -> Arc<[u8]> {
        if self.arrivals.iter().any(|a| a.slot == slot) {
            return Arc::from([]);
        }
        let arrival = Arrival {
            slot,
            world,
            owner,
            wire: wire.to_vec(),
            since: Instant::now(),
        };
        match self.create(state, &arrival.world, arrival.owner).await {
            true => self.arrivals.push(arrival),
            false => return failed_entry().into(),
        }
        Arc::from([])
    }

    /// Begins to create a world unless that has begun. False if it cannot be made.
    async fn create(
        &mut self,
        state: &EngineState,
        id: &WorldId,
        owner: Option<AccountId>,
    ) -> bool {
        let Some(ledger) = &self.ledger else {
            return false;
        };
        let size = ledger::Ledger::size(state);
        match ledger.create_later(id, size, owner).await {
            // Counts as owned from now on, so nobody exceeds a limit meanwhile.
            Ok(true) => {
                if let Some(owner) = owner {
                    self.directory.entered(id.clone(), owner);
                }
                true
            }
            Ok(false) => true,
            Err(_) => false,
        }
    }

    /// Notes worlds that are stored by now and gives up on others.
    pub(super) async fn arrivals_step(&mut self, state: &EngineState) {
        let Some(ledger) = &self.ledger else {
            return;
        };
        for (id, result) in ledger.created(false).await {
            match result {
                // An earlier attempt may have stored it for somebody else.
                Ok(Some(owner)) => self.directory.set_owner(&id, owner),
                Ok(None) => {}
                Err(_) => {
                    eprintln!("qa world {id} could not be stored");
                    self.directory.release(&id);
                    self.refuse_arrivals(|a| a.world == id);
                }
            }
        }
        self.refuse_arrivals(|a| a.since.elapsed() >= PATIENCE);
        // Those for whom there was no room before.
        for n in 0..self.arrivals.len() {
            let (id, owner) = (self.arrivals[n].world.clone(), self.arrivals[n].owner);
            if !self.create(state, &id, owner).await {
                self.refuse_arrivals(|a| a.world == id);
                return;
            }
        }
    }
    fn refuse_arrivals(&mut self, which: impl Fn(&Arrival) -> bool) {
        let (refused, kept) = std::mem::take(&mut self.arrivals)
            .into_iter()
            .partition(|a| which(a));
        self.arrivals = kept;
        let refused: Vec<Arrival> = refused;
        for arrival in refused {
            self.hub.push(1 << arrival.slot, failed_entry());
        }
    }

    /// The next request that can be handled again.
    pub(super) async fn next_arrival(&mut self) -> Option<(usize, Vec<u8>)> {
        let ledger = self.ledger.as_ref()?;
        for n in 0..self.arrivals.len() {
            if ledger.knows(&self.arrivals[n].world).await {
                let arrival = self.arrivals.remove(n);
                return Some((arrival.slot, arrival.wire));
            }
        }
        None
    }
}
