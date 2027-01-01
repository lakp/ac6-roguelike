//! Describes the game's objects by what they hold, to learn how they are connected.

use crate::module::GameModule;
use crate::process::Process;
use ac6rl_core::memory::{Memory, graph_word};
use std::collections::{BTreeMap, VecDeque};

/// How much of each object to look at.
const SIZE: usize = 0x180;

/// The object at `root` and those it leads to, nearest first: one line for each, with what it holds.
/// `#n` is another object, `+n` a place in the game's executable. Nothing that may be text is shown.
pub fn graph(module: &GameModule, root: u64, most: usize) -> Vec<String> {
    let mut numbers = BTreeMap::from([(root, 0)]);
    let mut queue = VecDeque::from([root]);
    let mut lines = Vec::new();
    while let Some(object) = queue.pop_front() {
        // It can end before the memory does, or close to where the memory does.
        let sizes = [SIZE, SIZE / 2, SIZE / 8];
        let Some(bytes) = sizes.iter().find_map(|size| Process.bytes(object, *size)) else {
            lines.push(format!("#{}: cannot be read", lines.len()));
            continue;
        };
        let mut held = Vec::new();
        for (i, word) in bytes.as_chunks::<8>().0.iter().enumerate() {
            let word = u64::from_le_bytes(*word);
            let text = if module.contains(word) {
                format!("+{:#x}", module.rva(word))
            } else if let Some(number) = numbers.get(&word) {
                format!("#{number}")
            } else if word % 8 == 0 && word > 0x1_0000 && Process.u64(word).is_some() {
                let number = numbers.len();
                if number >= most {
                    continue;
                }
                numbers.insert(word, number);
                queue.push_back(word);
                format!("#{number}")
            } else if let Some(text) = graph_word(word) {
                text
            } else {
                continue;
            };
            held.push(format!("{:x}={text}", 8 * i));
        }
        lines.push(format!("#{}: {}", lines.len(), held.join(" ")));
    }
    lines
}
