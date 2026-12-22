use super::{Layout, Row};
use crate::markdown::Task;
use gpui::{Bounds, Pixels, point, px, size};

pub(in crate::editor) const TASK_GUTTER: Pixels = px(20.);

pub(super) struct TaskRow {
    pub index: usize,
    pub row: usize,
    pub task: Task,
}

impl Layout {
    pub(in crate::editor) fn task_controls(
        &self,
        visible: Bounds<Pixels>,
    ) -> impl Iterator<Item = (&Task, Bounds<Pixels>)> {
        let first = self.tasks.partition_point(|entry| {
            let row = &self.rows[entry.row];
            self.shift.y + row.y + row.height <= visible.top()
        });
        self.tasks[first..]
            .iter()
            .map(|entry| {
                let Row { height, .. } = self.rows[entry.row];
                let origin = self.at(entry.row, entry.index) - point(TASK_GUTTER, px(0.));
                let bounds = Bounds::new(origin, size(TASK_GUTTER, height));
                (&entry.task, bounds)
            })
            .take_while(move |(_, bounds)| bounds.top() < visible.bottom())
            .filter(move |(_, bounds)| bounds.intersects(&visible))
    }

    pub(in crate::editor) fn has_tasks(&self) -> bool {
        !self.tasks.is_empty()
    }

    pub(in crate::editor) fn task_palette(&self) -> crate::style::Palette {
        self.palette
    }
}
