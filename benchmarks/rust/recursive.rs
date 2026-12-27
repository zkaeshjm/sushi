enum Tree {
    Leaf,
    Node(i64, Box<Tree>, Box<Tree>),
}

fn make_tree(depth: i64) -> Tree {
    if depth == 0 {
        return Tree::Leaf;
    }
    Tree::Node(
        depth,
        Box::new(make_tree(depth - 1)),
        Box::new(make_tree(depth - 1)),
    )
}

fn total(tree: &Tree) -> i64 {
    match tree {
        Tree::Leaf => 0,
        Tree::Node(value, low, high) => value.wrapping_add(total(low)).wrapping_add(total(high)),
    }
}

fn main() {
    let mut acc: i64 = 0;
    for _ in 0..=199_999i64 {
        let tree = make_tree(6);
        acc = acc.wrapping_add(total(&tree));
    }
    println!("{acc}");
}
