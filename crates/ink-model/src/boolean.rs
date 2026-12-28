//! Groups that draw their layers combined into one outline.

use super::*;

impl Node {
    /// How a boolean group combines its layers, from the back. `None` for any other layer.
    pub fn boolean(&self) -> Option<BooleanOp> {
        self.shape.boolean.filter(|_| self.kind == Kind::Group)
    }

    pub fn is_boolean(&self) -> bool {
        self.boolean().is_some()
    }

    /// Whether the layer has an outline that a boolean group can use.
    pub fn check_operand(&self) -> Result<(), String> {
        let fits = match self.kind {
            Kind::Rectangle | Kind::Ellipse | Kind::Path => true,
            Kind::Frame => self.children.is_empty(),
            Kind::Group => self.is_boolean(),
            Kind::Text | Kind::Instance => false,
        };
        if fits {
            return Ok(());
        }
        Err(format!(
            "“{}” cannot be part of a boolean group. Use rectangles, ellipses, paths, empty frames \
             or other boolean groups",
            self.name
        ))
    }
}

impl Document {
    pub(crate) fn check_boolean(&self, node: &Node) -> Result<(), String> {
        if !node.is_boolean() {
            return Ok(());
        }
        if node.layout.direction != Direction::Free {
            return Err(format!(
                "“{}” combines its layers where they are, so it cannot lay them out",
                node.name
            ));
        }
        let mut children = node.children.iter().filter_map(|id| self.nodes.get(id));
        children.try_for_each(Node::check_operand)
    }
}
