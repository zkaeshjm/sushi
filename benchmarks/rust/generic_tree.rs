enum Tree<T> {
    Leaf,
    Node(T, Box<Tree<T>>, Box<Tree<T>>),
}

fn make_tree(depth: i64) -> Tree<i64> {
    if depth == 0 {
        return Tree::Leaf;
    }
    Tree::Node(
        depth,
        Box::new(make_tree(depth - 1)),
        Box::new(make_tree(depth - 1)),
    )
}

fn fold_tree<T: Copy + std::ops::Add<Output = T>>(seed: T, tree: &Tree<T>) -> T {
    match tree {
        Tree::Leaf => seed,
        Tree::Node(value, low, high) => *value + fold_tree(seed, low) + fold_tree(seed, high),
    }
}

fn main() {
    let mut acc: i64 = 0;
    for _ in 0..=99_999i64 {
        let tree = make_tree(6);
        acc += fold_tree(0, &tree);
    }
    println!("{acc}");
}
