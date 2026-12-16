//! Input identities across a committed screen replacement.
use super::{Element, Node, ViewError, Widget};
use std::collections::HashMap;

pub(super) struct Reconcile {
    siblings: HashMap<(Option<usize>, u64), usize>,
    old_to_new: Vec<Option<usize>>,
}

impl Reconcile {
    pub(super) fn with_capacity(nodes: usize) -> Self {
        Self {
            siblings: HashMap::with_capacity(nodes),
            old_to_new: Vec::with_capacity(nodes),
        }
    }

    /// An unchanged tree inherits the committed parent order and key uniqueness.
    /// Otherwise return a complete mapping, including None for removed widgets.
    pub(super) fn prepare<A>(
        &mut self,
        current: &[Node<A>],
        next: &[Element<A>],
    ) -> Result<Option<&[Option<usize>]>, ViewError> {
        if current.len() == next.len()
            && current.iter().zip(next).all(|(node, e)| {
                node.element.parent == e.parent
                    && node.element.key == e.key
                    && same_kind(&node.element.widget, &e.widget)
            })
        {
            return Ok(None);
        }

        self.siblings.clear();
        for (i, e) in next.iter().enumerate() {
            if (i == 0 && e.parent.is_some()) || (i != 0 && e.parent.is_none_or(|p| p >= i)) {
                return Err(ViewError::InvalidParent);
            }
            if self.siblings.insert((e.parent, e.key), i).is_some() {
                return Err(ViewError::DuplicateKey);
            }
        }
        self.old_to_new.clear();
        for node in current {
            let index = self.find(&node.element, next);
            self.old_to_new.push(index);
        }
        Ok(Some(&self.old_to_new))
    }

    fn find<A>(&self, old: &Element<A>, next: &[Element<A>]) -> Option<usize> {
        // Both orders are parent-first. Losing an ancestor invalidates its whole subtree.
        let parent = match old.parent {
            Some(p) => Some(self.old_to_new[p]?),
            None => None,
        };
        let &i = self.siblings.get(&(parent, old.key))?;
        same_kind(&old.widget, &next[i].widget).then_some(i)
    }
}

fn same_kind<A>(a: &Widget<A>, b: &Widget<A>) -> bool {
    match (a, b) {
        (Widget::Control(a), Widget::Control(b)) => a.kind == b.kind,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}
