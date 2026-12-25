//! The map: areas follow the space, nothing overlaps, everything stays inside its folder.

use raiox::tree::{Folder, FolderId, ROOT, Tree};
use raiox::treemap::*;
use std::collections::HashMap;

const HEADER: f64 = 20.0;
const EPS: f64 = 1e-6;

/// Small and always the same: enough to make up sizes.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn up_to(&mut self, n: usize) -> usize {
        (self.next() * n as f64) as usize
    }
}

fn made_up(seed: u64, levels: usize, folders: usize, files: usize) -> Tree {
    fn fill(t: &mut Tree, id: FolderId, left: usize, dice: &mut Dice, (folders, files): (usize, usize)) {
        for i in 0..dice.up_to(files + 1) {
            let size = (4096.0 / (1.0 - dice.next()).powf(1.0 / 1.2)) as u64;
            t.folders[id as usize].add_file(&format!("f{i}"), size, size, 0);
        }
        if left > 0 {
            for i in 0..1 + dice.up_to(folders) {
                let child = t.folders.len() as FolderId;
                t.folders.push(Folder::new(format!("d{i}").into(), Some(id), false));
                t.folders[id as usize].folders.push(child);
                fill(t, child, left - 1, dice, (folders, files));
            }
        }
    }
    let mut t = Tree { folders: vec![Folder::new(r"X:\".into(), None, false)], ..Default::default() };
    fill(&mut t, ROOT, levels, &mut Dice(seed * 7919 + 1), (folders, files));
    t.add_up();
    t
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x + a.w > b.x + EPS && b.x + b.w > a.x + EPS && a.y + a.h > b.y + EPS && b.y + b.h > a.y + EPS
}

fn none_overlap(rects: &[Rect]) {
    for (i, a) in rects.iter().enumerate() {
        assert!(rects[i + 1..].iter().all(|b| !overlap(*a, *b)));
    }
}

fn parent(t: &Tree, b: &Block) -> Option<FolderId> {
    match b.what {
        What::Folder(f) => t.folder(f).parent(),
        What::File(f, _) | What::Smaller(f, _) => Some(f),
        What::Missing => Some(ROOT),
    }
}

#[test]
fn areas_follow_the_values() {
    let mut dice = Dice(42);
    for _ in 0..50 {
        let mut values: Vec<f64> = (0..1 + dice.up_to(60)).map(|_| 0.01 + dice.next() * 100.0).collect();
        values.sort_by(|a, b| b.total_cmp(a));
        let (w, h) = (10.0 + dice.next() * 2000.0, 10.0 + dice.next() * 1500.0);
        let rects = squares(&values, Rect { x: 5.0, y: 7.0, w, h });
        assert_eq!(rects.len(), values.len());
        let total: f64 = values.iter().sum();
        for (v, r) in values.iter().zip(&rects) {
            assert!((r.w * r.h - v / total * w * h).abs() < 1e-6 * w * h);
            assert!(r.x >= 5.0 - EPS && r.y >= 7.0 - EPS && r.x + r.w <= 5.0 + w + EPS && r.y + r.h <= 7.0 + h + EPS);
        }
        none_overlap(&rects);
    }
    let whole = Rect { x: 0.0, y: 0.0, w: 400.0, h: 400.0 };
    assert!(squares(&[1.0; 16], whole).iter().all(|r| (r.w / r.h - 1.0).abs() < 0.01));
    assert!(squares(&[], whole).is_empty());
    assert!(squares(&[1.0, 2.0], Rect { w: 0.0, ..whole }).iter().all(|r| r.w == 0.0 && r.h == 0.0));
}

#[test]
fn each_block_inside_its_folder() {
    for seed in 0..6 {
        let t = made_up(seed, 3, 6, 40);
        let blocks = build(&t, ROOT, 1600.0, 900.0, HEADER, 0, MOST_BLOCKS);
        let at: HashMap<FolderId, &Block> = blocks.iter().filter_map(|b| if let What::Folder(f) = b.what { Some((f, b)) } else { None }).collect();
        let mut children: HashMap<FolderId, Vec<Rect>> = HashMap::new();
        for b in &blocks[1..] {
            let p = parent(&t, b).unwrap();
            let around = at[&p];
            assert!(around.open);
            let (r, a) = (b.rect, around.rect);
            assert!(r.x >= a.x + MARGIN - EPS && r.y >= a.y + HEADER - EPS);
            assert!(r.x + r.w <= a.x + a.w - MARGIN + EPS && r.y + r.h <= a.y + a.h - MARGIN + EPS);
            children.entry(p).or_default().push(r);
        }
        children.values().for_each(|c| none_overlap(c));
    }
}

#[test]
fn the_area_of_a_block_is_its_space() {
    let t = made_up(3, 3, 6, 40);
    let blocks = build(&t, ROOT, 1600.0, 900.0, HEADER, 0, MOST_BLOCKS);
    let area = (1600.0 - 2.0 * MARGIN) * (900.0 - HEADER - MARGIN);
    let top: Vec<&Block> = blocks[1..].iter().filter(|b| parent(&t, b) == Some(ROOT)).collect();
    for b in &top {
        assert!((b.rect.w * b.rect.h - b.disk as f64 / t.root().disk as f64 * area).abs() < area * 1e-6);
    }
    assert_eq!(top.iter().map(|b| b.disk).sum::<u64>(), t.root().disk);
}

#[test]
fn what_is_too_small_is_put_together() {
    let mut t = Tree { folders: vec![Folder::new(r"X:\".into(), None, false)], ..Default::default() };
    t.folders[0].add_file("large", 1_000_000_000, 1_000_000_000, 0);
    (0..500).for_each(|i| t.folders[0].add_file(&format!("s{i}"), 100_000, 100_000, 0));
    t.add_up();
    let blocks = build(&t, ROOT, 800.0, 600.0, HEADER, 0, MOST_BLOCKS);
    let smaller: Vec<&Block> = blocks.iter().filter(|b| matches!(b.what, What::Smaller(..))).collect();
    assert_eq!(smaller.len(), 1);
    assert_eq!((smaller[0].what, smaller[0].disk), (What::Smaller(ROOT, 500), 50_000_000));
}

#[test]
fn the_missing_space_gets_a_block() {
    let t = made_up(2, 3, 6, 40);
    let blocks = build(&t, ROOT, 1600.0, 900.0, HEADER, t.root().disk, MOST_BLOCKS);
    assert_eq!(blocks.iter().filter(|b| b.what == What::Missing).count(), 1);
    assert_eq!(blocks[0].disk, 2 * t.root().disk);
}

#[test]
fn never_more_blocks_than_the_limit() {
    let t = made_up(5, 5, 8, 80);
    assert!(t.folders.len() > 1000);
    for most in [1, 500, MOST_BLOCKS] {
        assert!(build(&t, ROOT, 3440.0, 1300.0, HEADER, 0, most).len() <= most + MOST_CHILDREN);
    }
}

#[test]
fn an_empty_folder() {
    let mut t = Tree { folders: vec![Folder::new(r"X:\".into(), None, false)], ..Default::default() };
    t.add_up();
    assert_eq!(build(&t, ROOT, 800.0, 600.0, HEADER, 0, MOST_BLOCKS).len(), 1);
}
