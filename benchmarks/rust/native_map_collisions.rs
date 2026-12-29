use std::collections::HashMap;
use std::hash::{Hash, Hasher};

#[derive(Eq, PartialEq)]
struct CollisionKey(i64);

impl Hash for CollisionKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        0_u8.hash(state);
    }
}

fn main() {
    let mut values = HashMap::new();
    for i in 1_i64..=3_000 {
        values.insert(CollisionKey(i), i);
    }
    let lookup_total: i64 = (1_i64..=3_000)
        .map(|i| *values.get(&CollisionKey(i)).expect("inserted key"))
        .sum();
    let total: i64 = values.iter().map(|(key, value)| key.0 + value).sum();
    println!("{}", total + lookup_total);
    println!("{}", values.len());
}
