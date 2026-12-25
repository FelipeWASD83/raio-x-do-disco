//! Which rectangle each folder and file gets on the map. Only math: `ui::map` draws it.

use crate::tree::{FolderId, Item, Tree, items};
use std::collections::VecDeque;

/// Border of a folder around what is inside it.
pub const MARGIN: f64 = 3.0;
/// Smaller than this, in points, it goes into "smaller items".
const LEAST_AREA: f64 = 14.0 * 14.0;
pub const MOST_CHILDREN: usize = 250;
pub const MOST_BLOCKS: usize = 6000;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Folder(FolderId),
    /// A file, by the folder it is in and its position there.
    File(FolderId, u32),
    /// So many items of a folder, too small to be drawn.
    Smaller(FolderId, u64),
    Missing,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub rect: Rect,
    pub what: What,
    /// 0 for the folder that fills the map.
    pub level: usize,
    pub disk: u64,
    /// A folder with a header and what it has drawn inside.
    pub open: bool,
}

/// "Squarified" treemap (Bruls, Huizing and van Wijk): splits the rectangle in areas proportional to
/// each value, as close to squares as it can. Best from largest to smallest; same order out.
pub fn squares(values: &[f64], mut r: Rect) -> Vec<Rect> {
    let total: f64 = values.iter().sum();
    let nothing = |r: Rect| Rect { w: 0.0, h: 0.0, ..r };
    if total <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
        return vec![nothing(r); values.len()];
    }
    let scale = r.w * r.h / total;
    let mut out = Vec::with_capacity(values.len());
    let mut i = 0;
    while i < values.len() {
        let side = r.w.min(r.h);
        if side <= 1e-9 {
            out.resize(values.len(), nothing(r));
            break;
        }
        // Takes as many as make the worst shape of this strip better.
        let (mut end, mut sum, mut largest, mut least, mut worst) = (i, 0.0, 0.0f64, f64::INFINITY, f64::INFINITY);
        while end < values.len() {
            let a = values[end] * scale;
            let (s, l, m) = (sum + a, largest.max(a), least.min(a));
            let shape = (side * side * l / (s * s)).max(s * s / (side * side * m));
            if end > i && shape > worst {
                break;
            }
            (sum, largest, least, worst) = (s, l, m, shape);
            end += 1;
        }
        let strip = &values[i..end];
        if r.w >= r.h {
            let w = sum / r.h;
            let mut y = r.y;
            for v in strip {
                let h = v * scale / w;
                out.push(Rect { x: r.x, y, w, h });
                y += h;
            }
            r.x += w;
            r.w -= w;
        } else {
            let h = sum / r.w;
            let mut x = r.x;
            for v in strip {
                let w = v * scale / h;
                out.push(Rect { x, y: r.y, w, h });
                x += w;
            }
            r.y += h;
            r.h -= h;
        }
        i = end;
    }
    out
}

/// The blocks with `top` filling w × h; a block always comes after the one around it. Goes level by
/// level, so that the limit cuts the deepest details and not whole folders.
pub fn build(tree: &Tree, top: FolderId, w: f64, h: f64, header: f64, missing: u64, most: usize) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut queue = VecDeque::from([(top, Rect { x: 0.0, y: 0.0, w, h }, 0, missing)]);
    while let Some((id, r, level, missing)) = queue.pop_front() {
        let folder = tree.folder(id);
        let total = folder.disk + missing;
        let used = blocks.len() + 1 + queue.len();
        let inside = Rect { x: r.x + MARGIN, y: r.y + header, w: r.w - 2.0 * MARGIN, h: r.h - header - MARGIN };
        let open = r.w >= 30.0 && r.h >= header + 10.0 && inside.w >= 8.0 && inside.h >= 8.0 && total > 0 && used < most;
        blocks.push(Block { rect: r, what: What::Folder(id), level, disk: total, open });
        if !open {
            continue;
        }
        let area = inside.w * inside.h;
        let shown: Vec<(Item, u64)> = items(tree, id, missing)
            .take(MOST_CHILDREN.min(most - used))
            .take_while(|(_, disk)| *disk > 0 && *disk as f64 / total as f64 * area >= LEAST_AREA)
            .collect();
        let rest = total - shown.iter().map(|(_, disk)| disk).sum::<u64>();
        let real = shown.iter().filter(|(i, _)| *i != Item::Missing).count();
        let left = (folder.folders.len() + folder.files.len() - real) as u64;
        let mut values: Vec<f64> = shown.iter().map(|(_, disk)| *disk as f64).collect();
        if rest > 0 {
            values.push(rest as f64);
        }
        let rects = squares(&values, inside);
        let level = level + 1;
        for ((item, disk), rect) in shown.iter().zip(&rects) {
            let what = match *item {
                Item::Folder(f) => {
                    queue.push_back((f, *rect, level, 0));
                    continue;
                }
                Item::File(i) => What::File(id, i),
                Item::Missing => What::Missing,
            };
            blocks.push(Block { rect: *rect, what, level, disk: *disk, open: false });
        }
        if let (true, Some(rect)) = (rest > 0, rects.last())
            && rect.w * rect.h >= 16.0
        {
            blocks.push(Block { rect: *rect, what: What::Smaller(id, left), level, disk: rest, open: false });
        }
    }
    blocks
}
