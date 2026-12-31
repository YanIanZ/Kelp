//! What players see when somebody enters or leaves a world: who came, how many are there, what
//! goes on, and what to do next.
use super::*;
use crate::logon;
use std::collections::BTreeMap;

/// Who is in a world, as far as the others have been told.
struct Visit {
    player: PlayerId,
    world: WorldId,
    /// Kept, because the name of a slot is gone once its player has left.
    name: String,
}
/// One for each slot.
#[derive(Default)]
pub(super) struct Visits(BTreeMap<usize, Visit>);

/// In a crowd nobody hears single doors.
const CROWD: u32 = 16;

impl Connections {
    /// Compares who is in the worlds with who was. Runs after avatars were sent, so that a
    /// bubble finds its player.
    pub(super) fn greet_step(&mut self, state: &EngineState, now: u64) {
        let (mut left, mut came) = (Vec::new(), Vec::new());
        for i in 0..LIMIT {
            let there = match self.native_spawned[i] {
                true => self.here(state, i),
                false => None,
            };
            let old = self.hub.visits.0.get(&i);
            if old.map(|v| (v.player, &v.world)) == there.as_ref().map(|(p, w)| (*p, w)) {
                continue;
            }
            left.extend(self.hub.visits.0.remove(&i));
            if let (Some((player, world)), Some((name, _))) = (there, self.tag(i)) {
                let visit = Visit {
                    player,
                    world,
                    name,
                };
                self.hub.visits.0.insert(i, visit);
                came.push(i);
            }
        }
        let mut shut = Vec::new();
        for v in left {
            let rest = self.visitors(&v.world, &came);
            let count = rest.count_ones();
            let line = format!("`5<`0{}`` left, `w{count} `5others here>``", v.name);
            self.hub.push(rest, logon::console(&line));
            // Clients play nothing at a player who is gone, so each hears it where they stand.
            if count <= CROWD {
                for (i, v) in self
                    .hub
                    .visits
                    .0
                    .iter()
                    .filter(|(i, _)| rest >> **i & 1 == 1)
                {
                    let packet = logon::sound(v.player.get() as i32, sounds::DOOR_SHUT);
                    shut.push((*i, packet));
                }
            }
        }
        for (i, packet) in shut {
            self.hub.push(1 << i, packet);
        }
        for i in came {
            self.greet(i, now);
        }
    }

    /// The slots in a world, without some.
    fn visitors(&self, world: &WorldId, without: &[usize]) -> u64 {
        let all = self.hub.visits.0.iter();
        all.filter(|(i, v)| v.world == *world && !without.contains(i))
            .fold(0, |all, (i, _)| all | 1 << i)
    }

    fn greet(&mut self, i: usize, now: u64) {
        let Some(v) = self.hub.visits.0.get(&i) else {
            return;
        };
        let (player, world, name) = (v.player, v.world.clone(), v.name.clone());
        let rest = self.visitors(&world, &[i]);
        let count = rest.count_ones() as usize;
        if rest != 0 {
            // Counts everyone, as Wureta does.
            let all = count + 1;
            let line = format!("`5<`0{name}`` entered, `w{all} `5others here>``");
            let id = player.get() as i32;
            self.hub.push(rest, logon::bubble(id, &line));
            self.hub.push(rest, logon::console(&line));
            if count <= CROWD as usize {
                self.hub.push(rest, logon::sound(id, sounds::DOOR_OPEN));
            }
        }
        let people = match count {
            0 => "Nobody else is".into(),
            1 => "`w1`` other person is".into(),
            n => format!("`w{n}`` other people are"),
        };
        let online = self.hub.visits.0.len();
        let mut lines = vec![format!(
            "World `w{world}`` entered. {people} here, `w{online}`` online."
        )];
        lines.extend(self.going_on(now));
        let goal = self.writers[i].and_then(|a| missions::next_goal(self.hub.quests.of(a), now));
        if let Some(goal) = goal {
            if goal.first {
                self.hub.push(1 << i, logon::overlay(&goal.text));
            }
            lines.push(goal.text);
        }
        lines.extend(self.hub.community.iter().map(|c| format!("Community: {c}")));
        for line in lines {
            self.hub.push(1 << i, logon::console(&line));
        }
    }
}
