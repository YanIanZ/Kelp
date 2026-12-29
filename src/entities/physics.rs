use crate::base::geometry::Bounds;
use crate::base::{ComfortError, ComfortResult, TilePos, Vec2};
use crate::worlds::{Liquid, TileFlags, TileGrid};
use comfort::prelude::Aabb2D;
use serde::{Deserialize, Serialize};

/// Tiles and seconds. Original values, not measurements of any other game.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PhysicsConfig {
    pub gravity: f32,
    pub max_fall: f32,
    pub walk_speed: f32,
    pub walk_acceleration: f32,
    /// Fraction of acceleration available in the air.
    pub air_control: f32,
    pub friction: f32,
    pub jump_speed: f32,
    /// Fraction of speed kept per second in liquids.
    pub liquid_drag: f32,
}

impl Default for PhysicsConfig {
    /// Jumps about 3.2 tiles high.
    fn default() -> Self {
        Self {
            gravity: 40.0,
            max_fall: 24.0,
            walk_speed: 8.0,
            walk_acceleration: 60.0,
            air_control: 0.5,
            friction: 50.0,
            jump_speed: 16.0,
            liquid_drag: 0.1,
        }
    }
}

impl PhysicsConfig {
    pub fn validate(&self) -> ComfortResult<()> {
        let all = [
            self.gravity,
            self.max_fall,
            self.walk_speed,
            self.walk_acceleration,
            self.air_control,
            self.friction,
            self.jump_speed,
            self.liquid_drag,
        ];
        // 60 tiles per second at 20 ticks is 3 tiles per step.
        if all.iter().all(|v| v.is_finite() && *v >= 0.0)
            && self.max_fall.max(self.walk_speed).max(self.jump_speed) <= 60.0
            && self.air_control <= 1.0
            && self.liquid_drag <= 1.0
        {
            Ok(())
        } else {
            Err(ComfortError::config("physics values out of range"))
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    /// -1 to 1.
    pub walk: f32,
    pub jump: bool,
    /// Fall through platforms.
    pub down: bool,
    /// Acceleration from wind, conveyors and similar.
    pub force: Vec2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    pub grounded: bool,
    pub ceiling: bool,
    pub wall: bool,
    pub in_liquid: bool,
    pub hazard: bool,
}

const SKIN: f32 = 0.001;
const MAX_STEP: f32 = 0.25;

/// Advances one body. Positions stay inside the world and outside solid tiles
/// provided the body started that way.
pub fn step(
    grid: &TileGrid,
    config: &PhysicsConfig,
    body: &mut Aabb2D,
    velocity: &mut Vec2,
    input: MoveInput,
    seconds: f32,
) -> ComfortResult<Contact> {
    if !(0.0..=0.25).contains(&seconds)
        || !velocity.is_finite()
        || !input.force.is_finite()
        || !input.walk.is_finite()
    {
        return Err(ComfortError::validation("invalid physics input"));
    }
    let in_liquid = grid
        .region(body.tiles())
        .any(|(_, t)| t.liquid() != Liquid::None);
    let standing = on_ground(grid, body, input.down);

    let control = if standing { 1.0 } else { config.air_control };
    let target = input.walk.clamp(-1.0, 1.0) * config.walk_speed;
    let rate = if input.walk != 0.0 {
        config.walk_acceleration * control
    } else {
        config.friction * control
    };
    let change = rate * seconds;
    velocity.x += (target - velocity.x).clamp(-change, change) + input.force.x * seconds;
    if input.jump && (standing || in_liquid) {
        velocity.y = -config.jump_speed;
    } else {
        velocity.y += config.gravity * seconds;
    }
    velocity.y += input.force.y * seconds;
    if in_liquid {
        let keep = 1.0 - (1.0 - config.liquid_drag) * seconds;
        *velocity = *velocity * keep;
    }
    let sideways = config.walk_speed.max(config.max_fall);
    velocity.x = velocity.x.clamp(-sideways, sideways);
    velocity.y = velocity
        .y
        .clamp(-config.max_fall.max(config.jump_speed), config.max_fall);

    let mut contact = Contact::default();
    let travel = *velocity * seconds;
    let steps = (travel.x.abs().max(travel.y.abs()) / MAX_STEP)
        .ceil()
        .max(1.0);
    let part = travel * (1.0 / steps);
    for _ in 0..steps as u32 {
        if part.x != 0.0 && velocity.x != 0.0 {
            let moved = Aabb2D {
                x: body.x + part.x,
                ..*body
            };
            if blocked(grid, &moved) {
                contact.wall = true;
                velocity.x = 0.0;
            } else {
                *body = moved;
            }
        }
        if part.y != 0.0 && velocity.y != 0.0 {
            let moved = Aabb2D {
                y: body.y + part.y,
                ..*body
            };
            let lands = part.y > 0.0 && crosses_platform(grid, body, &moved, input.down);
            if blocked(grid, &moved) || lands {
                if part.y > 0.0 {
                    // Rest exactly on the surface.
                    let feet = body.y + body.height;
                    let surface = (feet + part.y - SKIN).floor().max((feet - SKIN).ceil());
                    let rest = Aabb2D {
                        y: surface - body.height,
                        ..*body
                    };
                    if !blocked(grid, &rest) {
                        *body = rest;
                    }
                    contact.grounded = true;
                } else {
                    contact.ceiling = true;
                }
                velocity.y = 0.0;
            } else {
                *body = moved;
            }
        }
    }
    contact.grounded |= velocity.y >= 0.0 && on_ground(grid, body, input.down);
    contact.in_liquid = in_liquid;
    let touching = Aabb2D {
        x: body.x - SKIN,
        y: body.y - SKIN,
        width: body.width + 2.0 * SKIN,
        height: body.height + 2.0 * SKIN,
    };
    contact.hazard = grid.region(touching.tiles()).any(|(_, t)| t.is_hazard());
    Ok(contact)
}

fn shrunk(body: &Aabb2D) -> Aabb2D {
    Aabb2D {
        x: body.x + SKIN,
        y: body.y + SKIN,
        width: body.width - 2.0 * SKIN,
        height: body.height - 2.0 * SKIN,
    }
}

fn blocked(grid: &TileGrid, body: &Aabb2D) -> bool {
    shrunk(body).tiles().iter().any(|p| grid.is_solid(p))
}

/// Tiles directly below the feet, if the feet rest on a tile edge.
fn below(body: &Aabb2D) -> Option<impl Iterator<Item = TilePos>> {
    let feet = body.y + body.height;
    let row = feet.round();
    let tiles = shrunk(body).tiles();
    ((feet - row).abs() <= 2.0 * SKIN)
        .then(|| (0..tiles.width as i32).map(move |dx| TilePos::new(tiles.min.x + dx, row as i32)))
}

fn on_ground(grid: &TileGrid, body: &Aabb2D, down: bool) -> bool {
    below(body).is_some_and(|mut row| {
        row.any(|p| {
            grid.is_solid(p) || (!down && grid.get(p).is_some_and(|t| t.has(TileFlags::PLATFORM)))
        })
    })
}

fn crosses_platform(grid: &TileGrid, from: &Aabb2D, to: &Aabb2D, down: bool) -> bool {
    let (a, b) = (from.y + from.height, to.y + to.height);
    let row = (a - SKIN).ceil();
    let tiles = shrunk(from).tiles();
    !down
        && b > row
        && (0..tiles.width as i32).any(|dx| {
            grid.get(TilePos::new(tiles.min.x + dx, row as i32))
                .is_some_and(|t| t.has(TileFlags::PLATFORM))
        })
}
