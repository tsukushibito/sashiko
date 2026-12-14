//! Operation lists are applied to an isolated snapshot. Projects supply
//! brush rules, budgets, vocabulary and the final gameplay constraints.
use crate::asset::world::{Layers, Placement, Sample};
use crate::space::sculpt::Stroke;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Coordinates and radius are in metres in the authoring API.
    Sculpt {
        stroke: Stroke,
    },
    Add {
        item: Placement,
    },
    Move {
        id: String,
        x: i16,
        z: i16,
        scale: Option<u8>,
        turn: Option<u8>,
    },
    Remove {
        id: String,
    },
}

/// A rejected command never changes the caller's snapshot. There is no
/// operation that addresses generated scenery or selects by nearest object.
pub fn apply(
    base: &Layers,
    operations: &[Operation],
    sculpt: impl Fn(&mut Vec<Sample>, Stroke) -> Result<(), &'static str>,
) -> Result<Layers, String> {
    let mut result = base.clone();
    for (index, edit) in operations.iter().enumerate() {
        let items = &mut result.placements;
        let find = |id: &str| {
            items
                .iter()
                .position(|p| p.id == id)
                .ok_or_else(|| format!("operation {index}: unknown manual placement {id}"))
        };
        match edit {
            Operation::Sculpt { stroke } => sculpt(&mut result.terrain, *stroke)
                .map_err(|e| format!("operation {index}: {e}"))?,
            Operation::Add { item } => {
                if find(&item.id).is_ok() {
                    return Err(format!(
                        "operation {index}: duplicate placement {}",
                        item.id
                    ));
                }
                items.push(item.clone());
            }
            Operation::Remove { id } => {
                items.remove(find(id)?);
            }
            Operation::Move {
                id,
                x,
                z,
                scale,
                turn,
            } => {
                let i = find(id)?;
                let item = &mut items[i];
                item.x = *x;
                item.z = *z;
                if let Some(s) = scale {
                    item.scale = *s;
                }
                if let Some(t) = turn {
                    item.turn = *t;
                }
            }
        }
    }
    result.placements.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    Ok(result)
}
