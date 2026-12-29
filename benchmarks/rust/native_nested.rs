use std::collections::HashMap;

fn main() {
    let mut groups: Vec<Vec<i64>> = Vec::with_capacity(0);
    let mut by_id: HashMap<i64, Vec<i64>> = HashMap::new();
    for i in 1_i64..=4_000 {
        groups.push(vec![i, i + 1]);
        by_id.insert(i, vec![i, i + 1]);
    }
    let total: i64 = groups
        .iter()
        .flat_map(|group| group.iter())
        .chain(by_id.values().flat_map(|group| group.iter()))
        .sum();
    println!("{total}");
}
