//! Order of the desktop tasks. Persist task IDs, never the position of a checkbox.
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

pub const TASK_COUNT: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskOrder([usize; TASK_COUNT]);

#[derive(Clone, Copy)]
pub enum Direction {
    Up,
    Down,
}

impl Default for TaskOrder {
    fn default() -> Self {
        // The original execution sequence, followed by the disabled task.
        Self([0, 1, 6, 4, 8, 5, 7, 3, 2])
    }
}

impl TaskOrder {
    pub fn ids(self) -> [usize; TASK_COUNT] {
        self.0
    }

    pub fn moved(mut self, id: usize, direction: Direction) -> Option<Self> {
        let from = self.0.iter().position(|&item| item == id)?;
        let to = match direction {
            Direction::Up => from.checked_sub(1)?,
            Direction::Down if from + 1 < TASK_COUNT => from + 1,
            Direction::Down => return None,
        };
        self.0.swap(from, to);
        Some(self)
    }

    fn parse(text: &str) -> Option<Self> {
        let mut fields = text.trim().split(',');
        let mut ids = [0; TASK_COUNT];
        let mut seen = [false; TASK_COUNT];
        for slot in &mut ids {
            let id: usize = fields.next()?.trim().parse().ok()?;
            if id >= TASK_COUNT || seen[id] {
                return None;
            }
            seen[id] = true;
            *slot = id;
        }
        fields.next().is_none().then_some(Self(ids))
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).ok_or_else(|| io::ErrorKind::InvalidData.into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Finish the write before replacing the last usable file on the same volume.
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&temp)?;
        let result = (|| {
            file.write_all(self.0.map(|id| id.to_string()).join(",").as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_permutations_are_loaded() {
        for invalid in [
            "",
            "0,1,6",
            "0,1,6,4,8,5,7,3,3",
            "0,1,6,4,8,5,7,3,9",
            "0,1,6,4,8,5,7,3,2,broken",
            "0,1,,6,4,8,5,7,3,2",
        ] {
            assert_eq!(TaskOrder::parse(invalid), None, "{invalid}");
        }
        let order = TaskOrder::parse(" 7,0,1,6,4,8,5,3,2\r\n").unwrap();
        assert_eq!(order.ids(), [7, 0, 1, 6, 4, 8, 5, 3, 2]);
    }

    #[test]
    fn moving_uses_identity_and_swaps_only_adjacent_rows() {
        let order = TaskOrder::default();
        let moved = order.moved(7, Direction::Up).unwrap();
        assert_eq!(moved.ids(), [0, 1, 6, 4, 8, 7, 5, 3, 2]);
        assert_eq!(moved.moved(7, Direction::Down), Some(order));
        assert_eq!(order.ids(), [0, 1, 6, 4, 8, 5, 7, 3, 2]);
    }

    #[test]
    fn rejects_unknown_tasks_and_out_of_bounds_moves() {
        let order = TaskOrder::default();
        assert_eq!(order.moved(0, Direction::Up), None);
        assert_eq!(order.moved(2, Direction::Down), None);
        assert_eq!(order.moved(usize::MAX, Direction::Up), None);
    }
}
